// SPDX-License-Identifier: MIT
//
// Deinterleaver and depuncturer (IEEE Std 802.11-2016, 17.3.5.6 and 17.3.5.7): soft values in the order the
// subcarriers deliver them, one per clock, to pairs (A, B) for the Viterbi decoder, with a zero for every punctured bit.
//
// `frame_start` gives the parameters of a field (SIGNAL or DATA) and abandons anything unfinished. `steps` pairs are
// put out, the last marked `m_last`; what remains of the final symbol is padding and is dropped.
//
// Two banks of one symbol each: one is filled while the other is read.

`default_nettype none

module wifi_deinterleaver (
    input  wire              clk,
    input  wire              rst,
    input  wire              frame_start,
    input  wire [8:0]        n_cbps,        // coded bits per symbol: 48, 96, 192 or 288
    input  wire [9:0]        table_offset,  // where this symbol size starts in the interleaver table
    input  wire [1:0]        code_rate,     // 0: 1/2, 1: 2/3, 2: 3/4
    input  wire [15:0]       steps,         // trellis steps of the field
    input  wire signed [4:0] s_soft,
    input  wire              s_valid,
    output wire              s_ready,
    output reg signed [4:0]  m_a,
    output reg signed [4:0]  m_b,
    output reg               m_valid,
    input  wire              m_ready,
    output reg               m_last
);
    // For each symbol size, the position after interleaving of coded bit k: the same table the transmitter uses.
    reg [8:0] positions [0:623];
    initial $readmemh("tx_interleave.mem", positions);

    reg signed [4:0] memory [0:1023];  // {bank, position}
    reg [1:0] full;
    reg       write_bank, read_bank;
    reg [8:0] write_position;
    reg       active;

    assign s_ready = active && !full[write_bank] && !frame_start;
    wire write = s_valid && s_ready;
    wire write_end = write_position == n_cbps - 9'd1;
    always @(posedge clk) if (write) memory[{write_bank, write_position}] <= s_soft;

    // ---- reading: coded bit k of the symbol lies at positions[k] -----------------------------------------------------
    reg [8:0]  k;
    reg [1:0]  phase;          // position in the puncturing pattern
    reg        second;         // building B; A is held
    reg signed [4:0] held_a;
    reg [15:0] remaining;      // pairs still to put out

    // Which of this step's bits were sent.
    wire sent_a = !(code_rate == 2'd2 && phase == 2'd2);
    wire sent_b = !((code_rate == 2'd1 && phase == 2'd1) || (code_rate == 2'd2 && phase == 2'd1));
    wire sent = second ? sent_b : sent_a;

    // Two stages: look up the position, then fetch the value. `fetch` says the position is ready.
    reg        fetch;
    reg [8:0]  position;
    wire signed [4:0] value = sent ? memory[{read_bank, position}] : 5'sd0;

    wire room = !m_valid || m_ready;
    // A punctured bit needs no lookup.
    wire usable = active && full[read_bank] && remaining != 16'd0 && (!sent || fetch);
    wire step = usable && (!second || room);
    wire pair_done = step && second;
    wire symbol_read = step && sent && k == n_cbps - 9'd1;
    // The symbol is finished with once its last coded bit is used; a stolen B may still follow, but needs no memory.
    reg        release_pending;

    always @(posedge clk) begin
        position <= positions[table_offset + {1'b0, k}];
        fetch <= active && full[read_bank] && !(step && sent);

        if (rst) begin
            active <= 1'b0;
            m_valid <= 1'b0;
        end else if (frame_start) begin
            active <= 1'b1;
            full <= 2'b00;
            write_bank <= 1'b0;
            read_bank <= 1'b0;
            write_position <= 9'd0;
            k <= 9'd0;
            phase <= 2'd0;
            second <= 1'b0;
            fetch <= 1'b0;
            release_pending <= 1'b0;
            remaining <= steps;
            m_valid <= 1'b0;
            m_last <= 1'b0;
        end else begin
            if (write) begin
                write_position <= write_end ? 9'd0 : write_position + 9'd1;
                if (write_end) begin
                    full[write_bank] <= 1'b1;
                    write_bank <= !write_bank;
                end
            end
            if (room) m_valid <= pair_done;
            if (step) begin
                second <= !second;
                if (sent) k <= symbol_read ? 9'd0 : k + 9'd1;
                if (symbol_read) release_pending <= 1'b1;
                if (!second) held_a <= value;
            end
            if (pair_done) begin
                m_a <= held_a;
                m_b <= value;
                m_last <= remaining == 16'd1;
                remaining <= remaining - 16'd1;
                if (code_rate == 2'd0) phase <= 2'd0;
                else if ((code_rate == 2'd1 && phase == 2'd1) || phase == 2'd2) phase <= 2'd0;
                else phase <= phase + 2'd1;
                // Free the bank at the end of the pair that used its last bit.
                if (release_pending || symbol_read) begin
                    full[read_bank] <= 1'b0;
                    read_bank <= !read_bank;
                    release_pending <= 1'b0;
                end
            end
        end
    end
endmodule

`default_nettype wire
