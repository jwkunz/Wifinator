// SPDX-License-Identifier: MIT
//
// Test bench for wifi_tx: sends the frames of tx_vectors.txt (made from the Rust model) and compares every sample.
// Even-numbered frames meet random gaps on the octets and random back pressure on the samples. Odd-numbered frames are
// taken at the real pace, one sample every tenth clock (20 MS/s at 200 MHz), where the transmitter must never be late.

`timescale 1ns / 1ps

module tb_wifi_tx;
    reg clk = 1'b0;
    always #2.5 clk = !clk;

    reg         rst = 1'b1;
    reg         start_valid = 1'b0;
    wire        start_ready;
    reg  [3:0]  start_rate;
    reg  [11:0] start_length;
    reg  [6:0]  start_seed;
    reg  [7:0]  s_data = 8'd0;
    reg         s_valid = 1'b0;
    wire        s_ready;
    wire [15:0] m_i, m_q;
    wire        m_valid, m_last;
    reg         m_ready = 1'b0;

    wifi_tx dut (
        .clk(clk), .rst(rst),
        .start_valid(start_valid), .start_ready(start_ready),
        .start_rate(start_rate), .start_length(start_length), .start_seed(start_seed),
        .s_data(s_data), .s_valid(s_valid), .s_ready(s_ready),
        .m_i(m_i), .m_q(m_q), .m_valid(m_valid), .m_ready(m_ready), .m_last(m_last)
    );

    reg [7:0]  psdu [0:4095];
    reg [31:0] expected [0:131071];

    integer file, cases, c, got, i;
    integer rate, length, seed, samples;
    integer sent, received, errors, total_errors, cycles, pace, late;
    reg     running = 1'b0, paced = 1'b0, started = 1'b0, finished = 1'b0;
    integer random_seed = 12345;

    // Octets.
    always @(posedge clk) begin : feed
        integer next;
        if (running) begin
            next = sent + ((s_valid && s_ready) ? 1 : 0);
            sent <= next;
            if (!s_valid || s_ready) begin
                s_data <= psdu[next[11:0]];
                s_valid <= next < length && (paced || ($random(random_seed) & 3) != 0);
            end
        end else begin
            s_valid <= 1'b0;
            sent <= 0;
        end
    end

    // Samples.
    always @(posedge clk) begin
        if (running) begin
            cycles <= cycles + 1;
            if (paced) begin
                pace <= pace == 9 ? 0 : pace + 1;
                m_ready <= pace == 9;
                if (m_ready && !m_valid && started && !finished) late <= late + 1;
            end else begin
                m_ready <= ($random(random_seed) & 3) == 0 || (c % 4) == 2;
            end
            if (m_valid && m_ready) begin
                started <= 1'b1;
                if (received >= samples) begin
                    errors <= errors + 1;
                end else begin
                    if ({m_i, m_q} !== expected[received]) begin
                        if (errors < 8)
                            $display("TB case %0d sample %0d: got %h%h, want %h", c, received, m_i, m_q,
                                     expected[received]);
                        errors <= errors + 1;
                    end
                    if (m_last !== (received == samples - 1)) begin
                        if (errors < 8) $display("TB case %0d sample %0d: m_last %b", c, received, m_last);
                        errors <= errors + 1;
                    end
                end
                if (m_last) finished <= 1'b1;
                received <= received + 1;
            end
        end else begin
            m_ready <= 1'b0;
            cycles <= 0;
            pace <= 0;
            late <= 0;
            received <= 0;
            errors <= 0;
            started <= 1'b0;
            finished <= 1'b0;
        end
    end

    initial begin
        file = $fopen("tx_vectors.txt", "r");
        if (file == 0) begin
            $display("TB FAIL: no tx_vectors.txt");
            $finish;
        end
        got = $fscanf(file, "%d", cases);
        total_errors = 0;
        repeat (5) @(posedge clk);
        rst <= 1'b0;
        for (c = 0; c < cases; c = c + 1) begin
            got = $fscanf(file, "%d %d %d %d", rate, length, seed, samples);
            for (i = 0; i < length; i = i + 1) got = $fscanf(file, "%h", psdu[i]);
            for (i = 0; i < samples; i = i + 1) got = $fscanf(file, "%h", expected[i]);

            @(posedge clk);
            while (!start_ready) @(posedge clk);
            paced <= c[0];
            start_rate <= rate;
            start_length <= length;
            start_seed <= seed;
            start_valid <= 1'b1;
            @(posedge clk);
            while (!start_ready) @(posedge clk);
            start_valid <= 1'b0;
            running <= 1'b1;

            @(posedge clk);
            while (!finished && cycles < 40 * samples + 20000) @(posedge clk);
            // Anything extra would show up now.
            repeat (200) @(posedge clk);
            if (!finished) begin
                $display("TB case %0d: stopped after %0d of %0d samples", c, received, samples);
                total_errors = total_errors + 1;
            end
            if (received != samples || errors != 0 || sent != length || (paced && late != 0)) begin
                $display("TB case %0d (rate bits %0d, %0d octets, %0s): %0d samples of %0d, %0d errors, %0d octets, %0d late",
                         c, rate, length, paced ? "paced" : "random", received, samples, errors, sent, late);
                total_errors = total_errors + 1;
            end
            running <= 1'b0;
            paced <= 1'b0;
            @(posedge clk);
            if (total_errors > 5) c = cases;
        end
        if (total_errors == 0) $display("TB PASS: %0d frames", cases);
        else $display("TB FAIL: %0d", total_errors);
        $finish;
    end
endmodule
