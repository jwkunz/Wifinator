// SPDX-License-Identifier: MIT
//
// Viterbi decoder for the 802.11 convolutional code (constraint length 7, generators 133 and 171 octal), soft input,
// all 64 add-compare-selects in parallel. It reproduces crates/wifi-phy/src/fixed/viterbi.rs bit for bit.
//
// Input: one pair of soft values per data bit (A then B of the encoder), 5 bits signed, within -15..15, positive
// meaning one and zero meaning nothing known (a punctured bit). `s_last` marks the final pair of a block; the encoder
// must have ended in state zero (the block ends with six tail bits). Output: the decoded bits in order, `m_last` on the
// final one. The next block may be offered at any time; it is accepted when this one has left.
//
// Traceback: decisions are kept in a 256-step memory. Whenever 160 steps are undecided, the path is traced back from
// the newest and the oldest 64 bits are put out. At the end of a block the rest is traced from state zero.
//
// Rate: at least 64 bits in about 165 clocks when the output is taken freely (0.39 bit per clock, 77 Mb/s at
// 200 MHz). The last bit of a block follows its last input by at most about 330 clocks.

`default_nettype none

module wifi_viterbi (
    input  wire              clk,
    input  wire              rst,
    input  wire signed [4:0] s_a,
    input  wire signed [4:0] s_b,
    input  wire              s_valid,
    output wire              s_ready,
    input  wire              s_last,
    output reg               m_bit,
    output reg               m_valid,
    input  wire              m_ready,
    output reg               m_last
);
    localparam DEPTH = 96, BLOCK = 64;
    localparam [8:0] FULL = DEPTH + BLOCK;
    // Path metrics wrap around; differences stay below half the range (see the model's tests).
    localparam W = 11;
    localparam signed [W-1:0] START_PENALTY = 11'sd400;

    // ============================================================================================ add-compare-select
    reg              accepted_last;   // the block's final pair has been taken
    reg              bm_valid, bm_last;
    reg signed [6:0] bm00, bm01, bm10, bm11;  // gain of a branch with encoder outputs (A, B)

    // Steps committed to the decision memory, and how many of them are not yet claimed by a traceback.
    reg [7:0] write_address;
    reg [8:0] undecided;
    reg       committed_last;

    wire [8:0] occupied = undecided + {8'd0, bm_valid};
    assign s_ready = !rst && !accepted_last && occupied < FULL;
    wire accept = s_valid && s_ready;
    wire block_done;  // the block has completely left: start over

    wire signed [6:0] a = s_a, b = s_b;
    always @(posedge clk) begin
        bm_valid <= accept;
        if (accept) begin
            bm_last <= s_last;
            bm00 <= -a - b;
            bm01 <= -a + b;
            bm10 <= a - b;
            bm11 <= a + b;
        end
        if (rst || block_done) accepted_last <= 1'b0;
        else if (accept && s_last) accepted_last <= 1'b1;
    end

    // ANCHOR: acs
    wire [63:0] decision;
    reg signed [W-1:0] metric [0:63];
    genvar n;
    generate
        for (n = 0; n < 64; n = n + 1) begin : acs
            // State n = {input, previous[5:1]}; its predecessors differ in previous[0]. The encoder's outputs on each
            // of the two branches are constants.
            localparam [5:0] LOW = (n * 2) % 64;
            localparam [5:0] HIGH = (n * 2) % 64 + 1;
            localparam [6:0] WINDOW_LOW = (n / 32) * 64 + (n * 2) % 64;
            localparam [6:0] WINDOW_HIGH = (n / 32) * 64 + (n * 2) % 64 + 1;
            localparam [1:0] OUT_LOW = {^(WINDOW_LOW & 7'o133), ^(WINDOW_LOW & 7'o171)};
            localparam [1:0] OUT_HIGH = {^(WINDOW_HIGH & 7'o133), ^(WINDOW_HIGH & 7'o171)};

            wire signed [6:0] gain_low = OUT_LOW == 2'b00 ? bm00 : OUT_LOW == 2'b01 ? bm01 :
                                         OUT_LOW == 2'b10 ? bm10 : bm11;
            wire signed [6:0] gain_high = OUT_HIGH == 2'b00 ? bm00 : OUT_HIGH == 2'b01 ? bm01 :
                                          OUT_HIGH == 2'b10 ? bm10 : bm11;
            wire signed [W-1:0] first = metric[LOW] + gain_low;
            wire signed [W-1:0] second = metric[HIGH] + gain_high;
            wire signed [W-1:0] difference = second - first;
            // second > first, correct across wrap-around.
            assign decision[n] = !difference[W-1] && difference != 0;
            always @(posedge clk) begin
                if (rst || block_done) metric[n] <= n == 0 ? {W{1'b0}} : -START_PENALTY;
                else if (bm_valid) metric[n] <= decision[n] ? second : first;
            end
        end
    endgenerate
    // ANCHOR_END: acs

    // ===================================================================================================== traceback
    (* ram_style = "block" *) reg [63:0] decisions [0:255];
    always @(posedge clk) if (bm_valid) decisions[write_address] <= decision;

    reg        tracing, finishing;     // a traceback is reading; it is the block's last
    reg        final_started;
    reg [7:0]  read_address;
    reg [8:0]  to_read;                // steps still to be read
    reg        data_valid;             // `read_data` holds a step of the current traceback
    reg [7:0]  data_offset;            // its distance from the traceback's oldest step
    reg        data_final;             // it is the last one
    reg [63:0] read_data;
    reg [5:0]  trace_state;
    reg [8:0]  emit_count;             // bits this traceback puts out

    // Decided bits wait here, in order, one bank being filled while the other is sent.
    reg        banks [0:511];
    reg        trace_bank, send_bank;
    reg [1:0]  bank_full, bank_last;
    reg [8:0]  bank_count [0:1];

    wire start_block = !tracing && !committed_last && undecided == FULL && !bank_full[trace_bank];
    wire start_final = !tracing && committed_last && !final_started && !bank_full[trace_bank];
    wire start = start_block || start_final;

    always @(posedge clk) read_data <= decisions[read_address];

    always @(posedge clk) begin
        data_valid <= 1'b0;
        data_final <= 1'b0;
        if (rst || block_done) begin
            write_address <= 8'd0;
            undecided <= 9'd0;
            committed_last <= 1'b0;
            final_started <= 1'b0;
            tracing <= 1'b0;
            to_read <= 9'd0;
            trace_bank <= 1'b0;
        end else begin
            if (bm_valid) begin
                write_address <= write_address + 8'd1;
                if (bm_last) committed_last <= 1'b1;
            end
            // A block traceback claims the oldest BLOCK steps, the final one all that remain.
            undecided <= undecided + {8'd0, bm_valid} -
                         (start_block ? BLOCK : start_final ? undecided : 9'd0);

            if (start) begin
                tracing <= 1'b1;
                finishing <= start_final;
                if (start_final) final_started <= 1'b1;
                read_address <= write_address - 8'd1;
                to_read <= undecided;
                emit_count <= start_final ? undecided : BLOCK;
                trace_state <= 6'd0;
            end else if (tracing) begin
                if (to_read != 9'd0) begin
                    // The data of this address arrives in the next clock.
                    data_valid <= 1'b1;
                    data_offset <= to_read[7:0] - 8'd1;
                    data_final <= to_read == 9'd1;
                    read_address <= read_address - 8'd1;
                    to_read <= to_read - 9'd1;
                end
                if (data_valid) begin
                    trace_state <= {trace_state[4:0], read_data[trace_state]};
                    if (data_final) begin
                        tracing <= 1'b0;
                        trace_bank <= !trace_bank;
                    end
                end
            end
        end
    end

    // The input bit of a step is the top bit of the state it leads to.
    always @(posedge clk) begin
        if (data_valid && {1'b0, data_offset} < emit_count) banks[{trace_bank, data_offset}] <= trace_state[5];
    end

    // ======================================================================================================== output
    reg [8:0] send_index;
    wire filled = data_valid && data_final;
    wire room = !m_valid || m_ready;
    wire send = bank_full[send_bank] && room;
    wire bank_sent = send && send_index == bank_count[send_bank] - 9'd1;
    // The block is finished when its final bit has been taken.
    assign block_done = m_valid && m_ready && m_last;

    always @(posedge clk) begin
        if (rst || block_done) begin
            bank_full <= 2'b00;
            send_bank <= 1'b0;
            send_index <= 9'd0;
            m_valid <= 1'b0;
            m_last <= 1'b0;
        end else begin
            if (filled) begin
                bank_full[trace_bank] <= 1'b1;
                bank_last[trace_bank] <= finishing;
                bank_count[trace_bank] <= emit_count;
            end
            if (room) m_valid <= send;
            if (send) begin
                m_bit <= banks[{send_bank, send_index[7:0]}];
                m_last <= bank_sent && bank_last[send_bank];
                send_index <= bank_sent ? 9'd0 : send_index + 9'd1;
            end
            if (bank_sent) begin
                bank_full[send_bank] <= 1'b0;
                send_bank <= !send_bank;
            end
        end
    end
endmodule

`default_nettype wire
