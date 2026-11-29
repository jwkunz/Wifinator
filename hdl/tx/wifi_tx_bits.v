// SPDX-License-Identifier: MIT
//
// The transmitter's bit processing for one OFDM symbol at a time (IEEE Std 802.11-2016, 17.3.5): framing, scrambler,
// convolutional encoder, puncturing and interleaver, one data bit per clock.
//
// `frame_start` takes the frame's parameters. Each `symbol_start` then produces the interleaved bits of the next
// symbol in `buffer` (SIGNAL when `is_signal`), and pulses `done`. The reader takes the bits from the bottom of the
// buffer, shifting it with `shift`, by the number of bits per subcarrier.

`default_nettype none

module wifi_tx_bits (
    input  wire         clk,
    input  wire         rst,
    input  wire         frame_start,
    input  wire [3:0]   rate_bits,     // the SIGNAL field's RATE, R1 in bit 0
    input  wire [11:0]  length,        // octets of the PSDU
    input  wire [6:0]   seed,          // initial scrambler state, not zero
    input  wire         symbol_start,
    input  wire         is_signal,
    input  wire [7:0]   n_dbps,        // data bits of a DATA symbol
    input  wire [1:0]   code_rate,     // 0: 1/2, 1: 2/3, 2: 3/4
    input  wire [9:0]   table_offset,  // where this symbol size starts in the interleaver table
    // PSDU octets.
    input  wire [7:0]   s_data,
    input  wire         s_valid,
    output wire         s_ready,
    input  wire         shift,
    input  wire [2:0]   shift_by,
    output reg          done,
    output reg  [287:0] buffer
);
    // For each of the four symbol sizes, the position after interleaving of coded bit k.
    reg [8:0] positions [0:623];
    initial $readmemh("tx_interleave.mem", positions);

    reg [23:0] signal_field;
    reg [15:0] data_end;      // index within the DATA field of the first bit after the PSDU
    reg [15:0] data_index;    // index within the DATA field of the next bit
    reg [6:0]  scrambler;
    reg [5:0]  history;       // the encoder's last six inputs, the newest in bit 5
    reg [7:0]  octet;
    reg        running;
    reg [7:0]  count;         // bits taken of this symbol
    reg [1:0]  phase;         // position in the puncturing pattern

    // SIGNAL: rate, a reserved zero, the length, even parity over those 17 bits, six zeros.
    wire [16:0] signal_front = {length, 1'b0, rate_bits};

    wire [7:0] symbol_bits = is_signal ? 8'd24 : n_dbps;
    wire in_psdu  = !is_signal && data_index >= 16'd16 && data_index < data_end;
    wire in_tail  = data_index >= data_end && data_index < data_end + 16'd6;
    // The PSDU starts at bit 16, so octet boundaries are multiples of eight.
    wire need_octet = in_psdu && data_index[2:0] == 3'd0;
    wire advance = running && !(need_octet && !s_valid);
    assign s_ready = running && need_octet;

    wire psdu_bit = need_octet ? s_data[0] : octet[data_index[2:0]];
    wire raw = is_signal ? signal_field[count[4:0]] : (in_psdu && psdu_bit);
    wire scramble_bit = scrambler[6] ^ scrambler[3];
    // The tail is sent as zeros whatever the scrambler says.
    wire coded_input = is_signal ? raw : (!in_tail && (raw ^ scramble_bit));

    // Generators 133 and 171 octal, bit 6 the present input.
    wire [6:0] window = {coded_input, history};
    wire out_a = ^(window & 7'o133);
    wire out_b = ^(window & 7'o171);

    // Rate 2/3 omits every second B; rate 3/4 omits B1 and A2 of every three.
    wire keep_a = !(code_rate == 2'd2 && phase == 2'd2);
    wire keep_b = !((code_rate == 2'd1 && phase == 2'd1) || (code_rate == 2'd2 && phase == 2'd1));

    // Pipeline to the buffer: 1 the bits to write, 2 their positions, 3 the write.
    reg [8:0] k;              // coded bits written of this symbol
    reg       p1_first, p1_second, p1_value0, p1_value1, p1_last;
    reg [9:0] p1_address;
    reg       p2_first, p2_second, p2_value0, p2_value1, p2_last;
    reg [8:0] p2_position0, p2_position1;

    wire symbol_end = count == symbol_bits - 8'd1;

    always @(posedge clk) begin
        p1_first <= 1'b0;
        p1_second <= 1'b0;
        p1_last <= 1'b0;
        if (rst) begin
            running <= 1'b0;
        end else if (frame_start) begin
            running <= 1'b0;
            signal_field <= {6'd0, ^signal_front, signal_front};
            data_end <= 16'd16 + {1'b0, length, 3'b000};
            data_index <= 16'd0;
            scrambler <= seed;
            history <= 6'd0;
        end else if (symbol_start) begin
            running <= 1'b1;
            count <= 8'd0;
            phase <= 2'd0;
            k <= 9'd0;
        end else if (advance) begin
            if (need_octet) octet <= s_data;
            if (!is_signal) begin
                data_index <= data_index + 16'd1;
                scrambler <= {scrambler[5:0], scramble_bit};
            end
            history <= window[6:1];
            if (code_rate == 2'd0) phase <= 2'd0;
            else if ((code_rate == 2'd1 && phase == 2'd1) || phase == 2'd2) phase <= 2'd0;
            else phase <= phase + 2'd1;

            p1_first <= 1'b1;
            p1_second <= keep_a && keep_b;
            p1_value0 <= keep_a ? out_a : out_b;
            p1_value1 <= out_b;
            p1_address <= table_offset + {1'b0, k};
            k <= k + ((keep_a && keep_b) ? 9'd2 : 9'd1);

            count <= count + 8'd1;
            if (symbol_end) begin
                running <= 1'b0;
                p1_last <= 1'b1;
            end
        end
    end

    always @(posedge clk) begin
        p2_first <= p1_first && !rst;
        p2_second <= p1_second && !rst;
        p2_last <= p1_last && !rst;
        p2_value0 <= p1_value0;
        p2_value1 <= p1_value1;
        p2_position0 <= positions[p1_address];
        p2_position1 <= positions[p1_address + 10'd1];
        done <= p2_last && !rst;
    end

    always @(posedge clk) begin
        if (shift) begin
            buffer <= buffer >> shift_by;
        end else begin
            if (p2_first) buffer[p2_position0] <= p2_value0;
            if (p2_second) buffer[p2_position1] <= p2_value1;
        end
    end
endmodule

`default_nettype wire
