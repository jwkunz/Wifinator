// SPDX-License-Identifier: MIT
//
// The receiver from soft bits to octets: deinterleaver, depuncturer, Viterbi decoder, and for the DATA field the
// descrambler and checksum. It reproduces wifi_phy::fixed::rx bit for bit.
//
// Pulse `frame_start` while `busy` is low, with `is_signal` high for the SIGNAL field (then `signal_valid` pulses with
// the decoded rate and length), or low with the DATA field's rate and length. Give the soft values symbol by symbol in
// subcarrier order: 5 bits signed, -15..15, positive meaning one.

`default_nettype none

module wifi_rx_bits (
    input  wire              clk,
    input  wire              rst,
    input  wire              frame_start,
    input  wire              is_signal,
    input  wire [3:0]        rate_bits,     // the SIGNAL field's RATE, R1 in bit 0
    input  wire [11:0]       length,        // octets of the PSDU, 1 to 4095
    output reg               busy,
    input  wire signed [4:0] s_soft,
    input  wire              s_valid,
    output wire              s_ready,
    // SIGNAL
    output reg               signal_valid,
    output reg               signal_ok,     // parity even, a rate that exists, a length of at least one
    output wire [3:0]        signal_rate,
    output wire [11:0]       signal_length,
    // DATA
    output wire [7:0]        m_data,
    output wire              m_valid,
    input  wire              m_ready,
    output wire              m_last,
    output wire              done,
    output wire              fcs_ok,
    output wire              scrambler_ok
);
    reg [8:0] n_cbps;
    reg [9:0] table_offset;
    reg [1:0] code_rate;
    always @* begin
        case (rate_bits)
            4'b1111: begin n_cbps = 9'd48;  table_offset = 10'd0;   code_rate = 2'd2; end  //  9
            4'b1010: begin n_cbps = 9'd96;  table_offset = 10'd48;  code_rate = 2'd0; end  // 12
            4'b1110: begin n_cbps = 9'd96;  table_offset = 10'd48;  code_rate = 2'd2; end  // 18
            4'b1001: begin n_cbps = 9'd192; table_offset = 10'd144; code_rate = 2'd0; end  // 24
            4'b1101: begin n_cbps = 9'd192; table_offset = 10'd144; code_rate = 2'd2; end  // 36
            4'b1000: begin n_cbps = 9'd288; table_offset = 10'd336; code_rate = 2'd1; end  // 48
            4'b1100: begin n_cbps = 9'd288; table_offset = 10'd336; code_rate = 2'd2; end  // 54
            default: begin n_cbps = 9'd48;  table_offset = 10'd0;   code_rate = 2'd0; end  //  6
        endcase
    end

    // The deinterleaver takes the parameters one clock after the start, from registers.
    reg        start_chain;
    reg        signal_field;
    reg [8:0]  field_cbps;
    reg [9:0]  field_offset;
    reg [1:0]  field_code;
    reg [15:0] field_steps;
    reg [11:0] field_length;
    always @(posedge clk) begin
        start_chain <= frame_start && !rst;
        if (frame_start) begin
            signal_field <= is_signal;
            field_cbps <= is_signal ? 9'd48 : n_cbps;
            field_offset <= is_signal ? 10'd0 : table_offset;
            field_code <= is_signal ? 2'd0 : code_rate;
            // SERVICE, the PSDU and the tail; the pad bits behind them carry nothing.
            field_steps <= is_signal ? 16'd24 : 16'd22 + {1'b0, length, 3'b000};
            field_length <= length;
        end
    end

    wire signed [4:0] a, b;
    wire pair_valid, pair_ready, pair_last;
    wifi_deinterleaver deinterleaver (
        .clk(clk), .rst(rst), .frame_start(start_chain),
        .n_cbps(field_cbps), .table_offset(field_offset), .code_rate(field_code), .steps(field_steps),
        .s_soft(s_soft), .s_valid(s_valid), .s_ready(s_ready),
        .m_a(a), .m_b(b), .m_valid(pair_valid), .m_ready(pair_ready), .m_last(pair_last)
    );

    wire bit_value, bit_valid, bit_ready, bit_last;
    wifi_viterbi viterbi (
        .clk(clk), .rst(rst),
        .s_a(a), .s_b(b), .s_valid(pair_valid), .s_ready(pair_ready), .s_last(pair_last),
        .m_bit(bit_value), .m_valid(bit_valid), .m_ready(bit_ready), .m_last(bit_last)
    );

    wire psdu_ready;
    assign bit_ready = signal_field || psdu_ready;
    wifi_rx_psdu psdu (
        .clk(clk), .rst(rst), .frame_start(start_chain), .length(field_length),
        .s_bit(bit_value), .s_valid(bit_valid && !signal_field), .s_ready(psdu_ready), .s_last(bit_last),
        .m_data(m_data), .m_valid(m_valid), .m_ready(m_ready), .m_last(m_last),
        .done(done), .fcs_ok(fcs_ok), .scrambler_ok(scrambler_ok)
    );

    // SIGNAL: RATE in bits 0 to 3, a reserved bit, LENGTH in 5 to 16, even parity over 0 to 17.
    reg [23:0] field;
    assign signal_rate = field[3:0];
    assign signal_length = field[16:5];
    wire [23:0] field_next = {bit_value, field[23:1]};
    wire rate_exists = field_next[3];  // R4 is one for each of the eight rates
    always @(posedge clk) begin
        signal_valid <= 1'b0;
        if (signal_field && bit_valid) begin
            field <= field_next;
            if (bit_last) begin
                signal_valid <= 1'b1;
                signal_ok <= !(^field_next[17:0]) && rate_exists && field_next[16:5] != 12'd0;
            end
        end
    end

    always @(posedge clk) begin
        if (rst) busy <= 1'b0;
        else if (frame_start) busy <= 1'b1;
        else if (bit_valid && bit_ready && bit_last) busy <= 1'b0;
    end
endmodule

`default_nettype wire
