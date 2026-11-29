// SPDX-License-Identifier: MIT
//
// 64-point inverse FFT, radix 2, decimation in time, one butterfly per clock, scaled by 1/2 in each of its six stages.
// The arithmetic is defined by crates/wifi-phy/src/fixed/mod.rs and must match it bit for bit.
//
// Use: pulse `clear` to zero the working memory, write the non-zero subcarriers by bin number, pulse `start`, wait
// for the `done` pulse, then read the samples in natural order. Do not write or read while `busy`.
//
// Values are {real[17:0], imaginary[17:0]} with 15 fraction bits.

`default_nettype none

module wifi_ifft64 (
    input  wire        clk,
    input  wire        rst,
    input  wire        clear,
    input  wire        wr_en,
    input  wire [5:0]  wr_bin,
    input  wire [35:0] wr_data,
    input  wire        start,
    output reg         busy,
    output reg         done,
    input  wire [5:0]  rd_index,
    output wire [35:0] rd_data
);
    // Twiddle factors e^(+j 2 pi k / 64), 14 fraction bits.
    reg [35:0] twiddles [0:31];
    initial $readmemh("tx_twiddle.mem", twiddles);

    // Working memory in registers: two reads and two writes in every clock.
    reg [35:0] work [0:63];

    // The input goes in at the bit-reversed address, so that the output comes out in natural order.
    wire [5:0] wr_reversed = {wr_bin[0], wr_bin[1], wr_bin[2], wr_bin[3], wr_bin[4], wr_bin[5]};

    // ---- Sequencing: 6 stages of 32 butterflies, then wait for the pipeline to empty --------------------------------
    reg [2:0] stage;
    reg [5:0] index;
    reg       issuing;

    // Stage A: addresses.
    reg       a_valid;
    reg [5:0] a_top, a_bottom;
    reg [4:0] a_twiddle;
    // Stage R: operands read.
    reg        r_valid;
    reg [5:0]  r_top, r_bottom;
    reg [35:0] r_a, r_b, r_w;
    // Stage M: products.
    reg               m_valid;
    reg [5:0]         m_top, m_bottom;
    reg [35:0]        m_a;
    reg signed [35:0] m_rr, m_ii, m_ri, m_ir;
    // Stage T: the rounded product w * b.
    reg               t_valid;
    reg [5:0]         t_top, t_bottom;
    reg [35:0]        t_a;
    reg signed [22:0] t_re, t_im;

    wire pipeline_empty = !a_valid && !r_valid && !m_valid && !t_valid;

    // Butterfly `index` of stage `stage`: its upper input has `stage` low bits of the index below the inserted zero.
    wire [5:0] low_mask   = (6'd1 << stage) - 6'd1;
    wire [5:0] offset     = index & low_mask;
    wire [5:0] top_addr   = ((index >> stage) << (stage + 3'd1)) | offset;
    wire [5:0] bottom_addr = top_addr + (6'd1 << stage);
    wire [5:0] twiddle_full = offset << (3'd5 - stage);

    always @(posedge clk) begin
        done <= 1'b0;
        a_valid <= 1'b0;
        if (rst) begin
            busy <= 1'b0;
            issuing <= 1'b0;
        end else if (start && !busy) begin
            busy <= 1'b1;
            issuing <= 1'b1;
            stage <= 3'd0;
            index <= 6'd0;
        end else if (busy) begin
            if (issuing) begin
                a_valid <= 1'b1;
                a_top <= top_addr;
                a_bottom <= bottom_addr;
                a_twiddle <= twiddle_full[4:0];
                index <= index + 6'd1;
                if (index == 6'd31) issuing <= 1'b0;
            end else if (pipeline_empty) begin
                // The next stage may read only what this one has finished writing.
                if (stage == 3'd5) begin
                    busy <= 1'b0;
                    done <= 1'b1;
                end else begin
                    stage <= stage + 3'd1;
                    index <= 6'd0;
                    issuing <= 1'b1;
                end
            end
        end
    end

    // ---- The pipeline ------------------------------------------------------------------------------------------------
    wire signed [17:0] b_re = r_b[35:18], b_im = r_b[17:0];
    wire signed [17:0] w_re = r_w[35:18], w_im = r_w[17:0];

    // Round the sum of two products once, to 15 fraction bits.
    wire signed [36:0] sum_re = $signed(m_rr) - $signed(m_ii) + 37'sd8192;
    wire signed [36:0] sum_im = $signed(m_ri) + $signed(m_ir) + 37'sd8192;

    // a +/- t, halved with rounding to nearest, ties upward.
    wire signed [17:0] a_re = t_a[35:18], a_im = t_a[17:0];
    wire signed [23:0] plus_re  = $signed(a_re) + $signed(t_re) + 24'sd1;
    wire signed [23:0] plus_im  = $signed(a_im) + $signed(t_im) + 24'sd1;
    wire signed [23:0] minus_re = $signed(a_re) - $signed(t_re) + 24'sd1;
    wire signed [23:0] minus_im = $signed(a_im) - $signed(t_im) + 24'sd1;
    wire [35:0] upper = {plus_re[18:1], plus_im[18:1]};
    wire [35:0] lower = {minus_re[18:1], minus_im[18:1]};

    always @(posedge clk) begin
        r_valid <= a_valid && !rst;
        r_top <= a_top;
        r_bottom <= a_bottom;
        r_a <= work[a_top];
        r_b <= work[a_bottom];
        r_w <= twiddles[a_twiddle];

        m_valid <= r_valid && !rst;
        m_top <= r_top;
        m_bottom <= r_bottom;
        m_a <= r_a;
        m_rr <= b_re * w_re;
        m_ii <= b_im * w_im;
        m_ri <= b_re * w_im;
        m_ir <= b_im * w_re;

        t_valid <= m_valid && !rst;
        t_top <= m_top;
        t_bottom <= m_bottom;
        t_a <= m_a;
        t_re <= sum_re[36:14];
        t_im <= sum_im[36:14];
    end

    integer i;
    always @(posedge clk) begin
        for (i = 0; i < 64; i = i + 1) begin
            if (t_valid && t_top == i[5:0]) work[i] <= upper;
            else if (t_valid && t_bottom == i[5:0]) work[i] <= lower;
            else if (wr_en && wr_reversed == i[5:0]) work[i] <= wr_data;
            else if (clear) work[i] <= 36'd0;
        end
    end

    assign rd_data = work[rd_index];
endmodule

`default_nettype wire
