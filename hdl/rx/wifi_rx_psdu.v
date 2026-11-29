// SPDX-License-Identifier: MIT
//
// The end of the receive chain (IEEE Std 802.11-2016, 17.3.5.5 and 9.2.4.8): descrambles the decoded DATA bits,
// gathers the PSDU's octets and checks its frame check sequence.
//
// `frame_start` gives the length. The decoded bits follow: 16 of SERVICE, 8 per octet, 6 of tail (`s_last` on the
// final one). The octets leave in order, `m_last` on the final one. `done` pulses after the final input bit, with
// `fcs_ok` and `scrambler_ok` (a state of all zeros cannot occur at a correct receiver).

`default_nettype none

module wifi_rx_psdu (
    input  wire        clk,
    input  wire        rst,
    input  wire        frame_start,
    input  wire [11:0] length,
    input  wire        s_bit,
    input  wire        s_valid,
    output wire        s_ready,
    input  wire        s_last,
    output reg  [7:0]  m_data,
    output reg         m_valid,
    input  wire        m_ready,
    output reg         m_last,
    output reg         done,
    output reg         fcs_ok,
    output reg         scrambler_ok
);
    reg [15:0] index;       // of the bit expected
    reg [15:0] data_end;
    reg [6:0]  scrambler;
    reg [6:0]  octet;
    reg [31:0] crc;

    assign s_ready = !m_valid || m_ready;
    wire take = s_valid && s_ready;

    // The first seven bits were sent as zeros, so they are the scrambling sequence itself, and the state after them.
    wire first_seven = index < 16'd7;
    wire sequence_bit = scrambler[6] ^ scrambler[3];
    wire plain = first_seven ? 1'b0 : s_bit ^ sequence_bit;
    wire in_psdu = index >= 16'd16 && index < data_end;
    wire octet_end = in_psdu && index[2:0] == 3'd7;

    // CRC-32, bits in the order sent. Over a frame followed by its correct FCS the register ends at a fixed value.
    wire [31:0] crc_next = {1'b0, crc[31:1]} ^ ((crc[0] ^ plain) ? 32'hedb88320 : 32'h0);

    always @(posedge clk) begin
        done <= 1'b0;
        if (rst) begin
            m_valid <= 1'b0;
            index <= 16'd0;
        end else if (frame_start) begin
            m_valid <= 1'b0;
            m_last <= 1'b0;
            index <= 16'd0;
            data_end <= 16'd16 + {1'b0, length, 3'b000};
            crc <= 32'hffffffff;
        end else begin
            if (m_ready) m_valid <= 1'b0;
            if (take) begin
                index <= index + 16'd1;
                scrambler <= {scrambler[5:0], first_seven ? s_bit : sequence_bit};
                if (index == 16'd6) scrambler_ok <= {scrambler[5:0], s_bit} != 7'd0;
                if (in_psdu) begin
                    crc <= crc_next;
                    octet <= {plain, octet[6:1]};
                end
                if (octet_end) begin
                    m_data <= {plain, octet};
                    m_valid <= 1'b1;
                    m_last <= index == data_end - 16'd1;
                end
                if (s_last) begin
                    done <= 1'b1;
                    fcs_ok <= crc == 32'hdebb20e3;
                end
            end
        end
    end
endmodule

`default_nettype wire
