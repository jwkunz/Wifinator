// SPDX-License-Identifier: MIT
//
// IEEE 802.11 OFDM transmitter, 6 to 54 Mb/s in 20 MHz: PSDU octets in, baseband samples out. It reproduces
// crates/wifi-phy/src/fixed/mod.rs bit for bit.
//
// Give the frame's rate, length and scrambler seed with `start_valid`/`start_ready`, then its octets (the FCS
// included) on the `s_` stream. The samples of the whole PPDU, preamble first, appear on the `m_` stream, 16-bit I
// and Q with 15 fraction bits, `m_last` marking the final one.
//
// Clock and rate: producing a symbol takes at most about 560 clocks and its 80 samples must not be consumed faster,
// so the clock must be at least 7 times the sample rate (140 MHz for 20 MS/s). The stream stalls (`m_valid` low) if
// the samples are taken faster than that, or if the octets come late; a radio cannot stall, so give it a paced
// consumer and have the octets ready.
//
// Structure:
//   producer: wifi_tx_bits -> subcarrier mapping and pilots -> wifi_ifft64 -> one of two sample banks
//   consumer: preamble from ROM, then the banks in turn, with the symbol boundaries smoothed (17.3.2.5)

`default_nettype none

module wifi_tx (
    input  wire        clk,
    input  wire        rst,
    input  wire        start_valid,
    output wire        start_ready,
    input  wire [3:0]  start_rate,    // the SIGNAL field's RATE bits, R1 in bit 0 (table 17-6)
    input  wire [11:0] start_length,  // 1 to 4095
    input  wire [6:0]  start_seed,    // not zero
    input  wire [7:0]  s_data,
    input  wire        s_valid,
    output wire        s_ready,
    output reg  [15:0] m_i,
    output reg  [15:0] m_q,
    output reg         m_valid,
    input  wire        m_ready,
    output reg         m_last
);
    // =============================================================================================== the frame =====
    reg [3:0]  rate_bits;
    wire       start = start_valid && start_ready;

    // Rate parameters (table 17-4).
    reg [2:0] n_bpsc;
    reg [1:0] code_rate;
    reg [7:0] n_dbps;
    reg [9:0] data_table;
    always @* begin
        case (rate_bits)
            //                bits per subcarrier, code, data bits per symbol, table offset
            4'b1111: begin n_bpsc = 3'd1; code_rate = 2'd2; n_dbps = 8'd36;  data_table = 10'd0;   end  //  9
            4'b1010: begin n_bpsc = 3'd2; code_rate = 2'd0; n_dbps = 8'd48;  data_table = 10'd48;  end  // 12
            4'b1110: begin n_bpsc = 3'd2; code_rate = 2'd2; n_dbps = 8'd72;  data_table = 10'd48;  end  // 18
            4'b1001: begin n_bpsc = 3'd4; code_rate = 2'd0; n_dbps = 8'd96;  data_table = 10'd144; end  // 24
            4'b1101: begin n_bpsc = 3'd4; code_rate = 2'd2; n_dbps = 8'd144; data_table = 10'd144; end  // 36
            4'b1000: begin n_bpsc = 3'd6; code_rate = 2'd1; n_dbps = 8'd192; data_table = 10'd336; end  // 48
            4'b1100: begin n_bpsc = 3'd6; code_rate = 2'd2; n_dbps = 8'd216; data_table = 10'd336; end  // 54
            default: begin n_bpsc = 3'd1; code_rate = 2'd0; n_dbps = 8'd24;  data_table = 10'd0;   end  //  6
        endcase
    end

    // ============================================================================================ the producer =====
    localparam P_IDLE = 3'd0, P_BITS = 3'd1, P_MAP = 3'd2, P_PILOTS = 3'd3, P_TRANSFORM = 3'd4, P_COPY = 3'd5,
               P_NEXT = 3'd6;
    reg [2:0]  producer;
    reg        is_signal;
    reg [15:0] bits_left;     // data bits (SERVICE, PSDU, tail) not yet in a symbol
    reg        last_symbol;
    reg [6:0]  polarity;      // generator of the pilot polarity, one step per symbol
    reg [5:0]  step;          // counter of the mapping, pilot and copy steps
    reg signed [6:0] carrier; // the data subcarrier being filled
    reg        write_bank;
    reg [1:0]  bank_full;
    reg [1:0]  bank_last;
    reg        symbol_start;
    reg        clear_transform, start_transform;
    wire       transform_done, bits_done;
    wire [287:0] bits;

    // The symbol in hand: SIGNAL is BPSK at rate 1/2.
    wire [2:0] symbol_bpsc = is_signal ? 3'd1 : n_bpsc;
    wire [1:0] symbol_code = is_signal ? 2'd0 : code_rate;
    wire [9:0] symbol_table = is_signal ? 10'd0 : data_table;

    wifi_tx_bits bit_processing (
        .clk(clk), .rst(rst),
        .frame_start(start), .rate_bits(start_rate), .length(start_length), .seed(start_seed),
        .symbol_start(symbol_start), .is_signal(is_signal),
        .n_dbps(n_dbps), .code_rate(symbol_code), .table_offset(symbol_table),
        .s_data(s_data), .s_valid(s_valid), .s_ready(s_ready),
        .shift(producer == P_MAP), .shift_by(symbol_bpsc),
        .done(bits_done), .buffer(bits)
    );

    // One axis of a constellation, K_MOD included, 15 fraction bits (tables 17-12 to 17-15). The bits are given
    // first bit (B0) highest.
    function [17:0] level16(input [1:0] b);
        case (b)
            2'b00: level16 = -18'sd31086;
            2'b01: level16 = -18'sd10362;
            2'b11: level16 = 18'sd10362;
            default: level16 = 18'sd31086;
        endcase
    endfunction
    function [17:0] level64(input [2:0] b);
        case (b)
            3'b000: level64 = -18'sd35393;
            3'b001: level64 = -18'sd25281;
            3'b011: level64 = -18'sd15169;
            3'b010: level64 = -18'sd5056;
            3'b110: level64 = 18'sd5056;
            3'b111: level64 = 18'sd15169;
            3'b101: level64 = 18'sd25281;
            default: level64 = 18'sd35393;
        endcase
    endfunction

    reg [35:0] point;
    always @* begin
        case (symbol_bpsc)
            3'd1: point = {bits[0] ? 18'sd32768 : -18'sd32768, 18'd0};
            3'd2: point = {bits[0] ? 18'sd23170 : -18'sd23170, bits[1] ? 18'sd23170 : -18'sd23170};
            3'd4: point = {level16({bits[0], bits[1]}), level16({bits[2], bits[3]})};
            default: point = {level64({bits[0], bits[1], bits[2]}), level64({bits[3], bits[4], bits[5]})};
        endcase
    end

    // The next data subcarrier skips the pilots and the centre.
    wire signed [6:0] following = carrier + 7'sd1;
    wire skip = following == -7'sd21 || following == -7'sd7 || following == 7'sd0 || following == 7'sd7 ||
                following == 7'sd21;

    // Pilots at -21, -7, 7, 21 with values 1, 1, 1, -1, times the symbol's polarity (17.3.5.9).
    wire polarity_bit = polarity[6] ^ polarity[3];
    wire pilot_negative = polarity_bit ^ (step[1:0] == 2'd3);
    wire [35:0] pilot = {pilot_negative ? -18'sd32768 : 18'sd32768, 18'd0};
    reg [5:0] pilot_bin;
    always @* begin
        case (step[1:0])
            2'd0: pilot_bin = 6'd43;  // -21
            2'd1: pilot_bin = 6'd57;  // -7
            2'd2: pilot_bin = 6'd7;
            default: pilot_bin = 6'd21;
        endcase
    end

    wire        wr_en = producer == P_MAP || producer == P_PILOTS;
    wire [5:0]  wr_bin = producer == P_MAP ? carrier[5:0] : pilot_bin;
    wire [35:0] wr_data = producer == P_MAP ? point : pilot;
    wire [35:0] transformed;

    wifi_ifft64 transform (
        .clk(clk), .rst(rst),
        .clear(clear_transform), .wr_en(wr_en), .wr_bin(wr_bin), .wr_data(wr_data),
        .start(start_transform), .busy(), .done(transform_done),
        .rd_index(step), .rd_data(transformed)
    );

    // Two banks of one period each, so one can be filled while the other is sent.
    reg [35:0] banks [0:127];
    reg [35:0] bank_first [0:1];  // sample 0 of each, needed to smooth the following boundary
    wire copy = producer == P_COPY && !bank_full[write_bank];
    always @(posedge clk) begin
        if (copy) banks[{write_bank, step}] <= transformed;
        if (copy && step == 6'd0) bank_first[write_bank] <= transformed;
    end

    wire bank_filled = copy && step == 6'd63;
    wire bank_emptied;
    reg  read_bank;

    always @(posedge clk) begin
        if (rst || start) begin
            bank_full <= 2'b00;
        end else begin
            if (bank_filled) begin
                bank_full[write_bank] <= 1'b1;
                bank_last[write_bank] <= last_symbol;
            end
            if (bank_emptied) bank_full[read_bank] <= 1'b0;
        end
    end

    always @(posedge clk) begin
        symbol_start <= 1'b0;
        clear_transform <= 1'b0;
        start_transform <= 1'b0;
        if (rst) begin
            producer <= P_IDLE;
        end else begin
            case (producer)
                P_IDLE: if (start) begin
                    rate_bits <= start_rate;
                    is_signal <= 1'b1;
                    last_symbol <= 1'b0;
                    bits_left <= 16'd22 + {1'b0, start_length, 3'b000};
                    polarity <= 7'h7f;
                    write_bank <= 1'b0;
                    symbol_start <= 1'b1;
                    producer <= P_BITS;
                end
                P_BITS: if (bits_done) begin
                    clear_transform <= 1'b1;
                    carrier <= -7'sd26;
                    step <= 6'd0;
                    producer <= P_NEXT;
                end
                // One clock for the clear to take effect.
                P_NEXT: producer <= P_MAP;
                P_MAP: begin
                    carrier <= skip ? following + 7'sd1 : following;
                    if (step == 6'd47) begin
                        step <= 6'd0;
                        producer <= P_PILOTS;
                    end else begin
                        step <= step + 6'd1;
                    end
                end
                P_PILOTS: begin
                    if (step == 6'd3) begin
                        step <= 6'd0;
                        polarity <= {polarity[5:0], polarity_bit};
                        start_transform <= 1'b1;
                        producer <= P_TRANSFORM;
                    end else begin
                        step <= step + 6'd1;
                    end
                end
                P_TRANSFORM: if (transform_done) producer <= P_COPY;
                P_COPY: if (copy) begin
                    step <= step + 6'd1;  // wraps to zero
                    if (step == 6'd63) begin
                        write_bank <= !write_bank;
                        if (last_symbol) begin
                            producer <= P_IDLE;
                        end else begin
                            // Account for the data symbol that comes next.
                            is_signal <= 1'b0;
                            last_symbol <= bits_left <= {8'd0, n_dbps};
                            bits_left <= bits_left - {8'd0, n_dbps};
                            symbol_start <= 1'b1;
                            producer <= P_BITS;
                        end
                    end
                end
                default: producer <= P_IDLE;
            endcase
        end
    end

    // ============================================================================================ the consumer =====
    reg [35:0] short_rom [0:15];
    reg [35:0] long_rom [0:63];
    initial $readmemh("tx_short.mem", short_rom);
    initial $readmemh("tx_long.mem", long_rom);

    localparam O_IDLE = 3'd0, O_SHORT = 3'd1, O_LONG = 3'd2, O_SYMBOL = 3'd3, O_TAIL = 3'd4, O_DRAIN = 3'd5;
    reg [2:0] consumer;
    reg [7:0] n;               // sample within the section
    reg [35:0] pending;        // half of the previous section's continuation

    // Where sample n of each section lies in its period: the long field starts half a period early, a symbol with its
    // cyclic prefix, 16 samples early.
    wire [5:0] long_index = n[5:0] + 6'd32;
    wire [5:0] symbol_index = n[5:0] + 6'd48;

    reg [35:0] sample, first;
    reg [7:0]  section_length;
    reg        available;
    always @* begin
        case (consumer)
            O_SHORT: begin sample = short_rom[n[3:0]]; first = short_rom[0]; section_length = 8'd160; available = 1'b1; end
            O_LONG: begin sample = long_rom[long_index]; first = long_rom[0]; section_length = 8'd160; available = 1'b1; end
            O_SYMBOL: begin
                sample = banks[{read_bank, symbol_index}];
                first = bank_first[read_bank];
                section_length = 8'd80;
                available = bank_full[read_bank];
            end
            O_TAIL: begin sample = pending; first = 36'd0; section_length = 8'd1; available = 1'b1; end
            default: begin sample = 36'd0; first = 36'd0; section_length = 8'd1; available = 1'b0; end
        endcase
    end

    // Half, rounded to nearest with ties upward.
    function signed [17:0] half(input signed [17:0] v);
        reg signed [18:0] s;
        begin
            s = v + 19'sd1;
            half = s[18:1];
        end
    endfunction

    wire signed [17:0] sample_re = sample[35:18], sample_im = sample[17:0];
    wire signed [17:0] pending_re = pending[35:18], pending_im = pending[17:0];
    wire smooth = n == 8'd0 && consumer != O_TAIL;
    wire signed [19:0] out_re = smooth ? half(sample_re) + pending_re : sample_re;
    wire signed [19:0] out_im = smooth ? half(sample_im) + pending_im : sample_im;

    function [15:0] saturate(input signed [19:0] v);
        if (v > 20'sd32767) saturate = 16'h7fff;
        else if (v < -20'sd32768) saturate = 16'h8000;
        else saturate = v[15:0];
    endfunction

    wire room = !m_valid || m_ready;
    wire emit = available && room;
    wire section_end = emit && n == section_length - 8'd1;
    assign bank_emptied = consumer == O_SYMBOL && section_end;
    assign start_ready = producer == P_IDLE && consumer == O_IDLE;

    always @(posedge clk) begin
        if (rst) begin
            consumer <= O_IDLE;
            m_valid <= 1'b0;
            m_last <= 1'b0;
        end else begin
            if (room) m_valid <= emit;
            if (emit) begin
                m_i <= saturate(out_re);
                m_q <= saturate(out_im);
                m_last <= consumer == O_TAIL;
                n <= section_end ? 8'd0 : n + 8'd1;
            end
            if (section_end) pending <= {half(first[35:18]), half(first[17:0])};
            case (consumer)
                O_IDLE: if (start) begin
                    consumer <= O_SHORT;
                    n <= 8'd0;
                    pending <= 36'd0;
                    read_bank <= 1'b0;
                end
                O_SHORT: if (section_end) consumer <= O_LONG;
                O_LONG: if (section_end) consumer <= O_SYMBOL;
                O_SYMBOL: if (section_end) begin
                    read_bank <= !read_bank;
                    if (bank_last[read_bank]) consumer <= O_TAIL;
                end
                O_TAIL: if (emit) consumer <= O_DRAIN;
                // Not ready for the next frame until the last sample has left.
                O_DRAIN: if (m_ready) consumer <= O_IDLE;
                default: consumer <= O_IDLE;
            endcase
        end
    end
endmodule

`default_nettype wire
