// SPDX-License-Identifier: MIT
//
// Test bench for wifi_viterbi: decodes the blocks of viterbi_vectors.txt (from the Rust model) one after another and
// compares every bit. Even-numbered blocks meet random gaps and back pressure; odd-numbered ones run freely, and for
// those the throughput and the delay after the last input are checked against what the module promises.

`timescale 1ns / 1ps

module tb_wifi_viterbi;
    reg clk = 1'b0;
    always #2.5 clk = !clk;

    reg               rst = 1'b1;
    reg signed [4:0]  s_a = 0, s_b = 0;
    reg               s_valid = 1'b0, s_last = 1'b0;
    wire              s_ready;
    wire              m_bit, m_valid, m_last;
    reg               m_ready = 1'b0;

    wifi_viterbi dut (
        .clk(clk), .rst(rst), .s_a(s_a), .s_b(s_b), .s_valid(s_valid), .s_ready(s_ready), .s_last(s_last),
        .m_bit(m_bit), .m_valid(m_valid), .m_ready(m_ready), .m_last(m_last)
    );

    integer soft_a [0:32767];
    integer soft_b [0:32767];
    integer expected [0:32767];

    integer file, cases, c, got, i, steps;
    integer sent, received, errors, total_errors, cycles, last_in_cycle, worst_delay, slowest;
    reg     running = 1'b0, free = 1'b0, finished = 1'b0;
    integer random_seed = 999;

    always @(posedge clk) begin : feed
        integer next;
        if (running) begin
            next = sent + ((s_valid && s_ready) ? 1 : 0);
            sent <= next;
            if (s_valid && s_ready && s_last) last_in_cycle <= cycles;
            if (!s_valid || s_ready) begin
                s_a <= soft_a[next % 32768];
                s_b <= soft_b[next % 32768];
                s_last <= next == steps - 1;
                s_valid <= next < steps && (free || ($random(random_seed) & 1));
            end
        end else begin
            s_valid <= 1'b0;
            sent <= 0;
        end
    end

    always @(posedge clk) begin
        if (running) begin
            cycles <= cycles + 1;
            m_ready <= free || (c % 6 == 2 ? ($random(random_seed) & 15) == 0 : ($random(random_seed) & 1));
            if (m_valid && m_ready) begin
                if (received >= steps || m_bit !== expected[received][0] || m_last !== (received == steps - 1)) begin
                    if (errors < 5)
                        $display("TB case %0d bit %0d: got %b last %b, want %0d", c, received, m_bit, m_last,
                                 expected[received]);
                    errors <= errors + 1;
                end
                if (m_last) finished <= 1'b1;
                received <= received + 1;
            end
        end else begin
            m_ready <= 1'b0;
            cycles <= 0;
            received <= 0;
            errors <= 0;
            finished <= 1'b0;
        end
    end

    initial begin
        file = $fopen("viterbi_vectors.txt", "r");
        if (file == 0) begin
            $display("TB FAIL: no viterbi_vectors.txt");
            $finish;
        end
        got = $fscanf(file, "%d", cases);
        total_errors = 0;
        worst_delay = 0;
        slowest = 0;
        repeat (5) @(posedge clk);
        rst <= 1'b0;
        for (c = 0; c < cases; c = c + 1) begin
            got = $fscanf(file, "%d", steps);
            for (i = 0; i < steps; i = i + 1) got = $fscanf(file, "%d %d", soft_a[i], soft_b[i]);
            for (i = 0; i < steps; i = i + 1) got = $fscanf(file, "%d", expected[i]);
            @(posedge clk);
            free <= c[0];
            running <= 1'b1;
            @(posedge clk);
            while (!finished && cycles < 60 * steps + 5000) @(posedge clk);
            repeat (50) @(posedge clk);
            if (!finished || received != steps || errors != 0) begin
                $display("TB case %0d (%0d steps, %0s): %0d bits, %0d errors", c, steps, free ? "free" : "stalled",
                         received, errors);
                total_errors = total_errors + 1;
            end
            if (free && finished) begin
                if (cycles - 50 - last_in_cycle > worst_delay) worst_delay = cycles - 50 - last_in_cycle;
                // Clocks per hundred bits, on blocks long enough for the rate to show.
                if (steps >= 1000 && 100 * last_in_cycle / steps > slowest) slowest = 100 * last_in_cycle / steps;
            end
            running <= 1'b0;
            @(posedge clk);
            if (total_errors > 5) c = cases;
        end
        $display("TB free running: at most %0d clocks per 100 bits, %0d clocks from the last input to the last bit",
                 slowest, worst_delay);
        // 270 clocks per 100 bits is 74 Mb/s at 200 MHz; the fastest rate needs 54.
        if (slowest > 270 || worst_delay > 500) total_errors = total_errors + 1;
        if (total_errors == 0) $display("TB PASS: %0d blocks", cases);
        else $display("TB FAIL: %0d", total_errors);
        $finish;
    end
endmodule
