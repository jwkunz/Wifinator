// SPDX-License-Identifier: MIT
//
// Test bench for wifi_rx_bits: the SIGNAL and DATA fields of rx_vectors.txt (from the Rust model), one after another,
// comparing every decoded value. Even-numbered fields meet random gaps and back pressure.

`timescale 1ns / 1ps

module tb_wifi_rx_bits;
    reg clk = 1'b0;
    always #2.5 clk = !clk;

    reg               rst = 1'b1;
    reg               frame_start = 1'b0, is_signal = 1'b0;
    reg [3:0]         rate_bits = 0;
    reg [11:0]        length = 0;
    wire              busy;
    reg signed [4:0]  s_soft = 0;
    reg               s_valid = 1'b0;
    wire              s_ready;
    wire              signal_valid, signal_ok;
    wire [3:0]        signal_rate;
    wire [11:0]       signal_length;
    wire [7:0]        m_data;
    wire              m_valid, m_last, done, fcs_ok, scrambler_ok;
    reg               m_ready = 1'b0;

    wifi_rx_bits dut (
        .clk(clk), .rst(rst), .frame_start(frame_start), .is_signal(is_signal), .rate_bits(rate_bits),
        .length(length), .busy(busy), .s_soft(s_soft), .s_valid(s_valid), .s_ready(s_ready),
        .signal_valid(signal_valid), .signal_ok(signal_ok), .signal_rate(signal_rate), .signal_length(signal_length),
        .m_data(m_data), .m_valid(m_valid), .m_ready(m_ready), .m_last(m_last), .done(done), .fcs_ok(fcs_ok),
        .scrambler_ok(scrambler_ok)
    );

    integer soft [0:131071];
    reg [7:0] expected [0:4095];

    integer file, cases, c, got, i;
    integer field, rate, octets, count, want_a, want_b, want_c;
    integer sent, received, errors, total_errors, cycles;
    reg     running = 1'b0, free = 1'b0, finished = 1'b0;
    integer random_seed = 4242;

    always @(posedge clk) begin : feed
        integer next;
        if (running) begin
            next = sent + ((s_valid && s_ready) ? 1 : 0);
            sent <= next;
            if (!s_valid || s_ready) begin
                s_soft <= soft[next % 131072];
                s_valid <= next < count && (free || ($random(random_seed) & 1));
            end
        end else begin
            s_valid <= 1'b0;
            sent <= 0;
        end
    end

    always @(posedge clk) begin
        if (running) begin
            cycles <= cycles + 1;
            m_ready <= free || ($random(random_seed) & 3) == 0;
            if (signal_valid) begin
                if (field != 1 || signal_ok !== want_a[0] || signal_rate !== want_b[3:0] ||
                    signal_length !== want_c[11:0]) begin
                    $display("TB case %0d SIGNAL: ok %b rate %0d length %0d, want %0d %0d %0d", c, signal_ok,
                             signal_rate, signal_length, want_a, want_b, want_c);
                    errors <= errors + 1;
                end
                finished <= 1'b1;
            end
            if (m_valid && m_ready) begin
                if (field != 0 || received >= octets || m_data !== expected[received] ||
                    m_last !== (received == octets - 1)) begin
                    if (errors < 5)
                        $display("TB case %0d octet %0d: got %h last %b, want %h", c, received, m_data, m_last,
                                 expected[received]);
                    errors <= errors + 1;
                end
                received <= received + 1;
            end
            if (done) begin
                if (field != 0 || scrambler_ok !== want_a[0] || fcs_ok !== want_b[0]) begin
                    $display("TB case %0d: scrambler_ok %b fcs_ok %b, want %0d %0d", c, scrambler_ok, fcs_ok, want_a,
                             want_b);
                    errors <= errors + 1;
                end
                finished <= 1'b1;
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
        file = $fopen("rx_vectors.txt", "r");
        if (file == 0) begin
            $display("TB FAIL: no rx_vectors.txt");
            $finish;
        end
        got = $fscanf(file, "%d", cases);
        total_errors = 0;
        repeat (5) @(posedge clk);
        rst <= 1'b0;
        for (c = 0; c < cases; c = c + 1) begin
            got = $fscanf(file, "%d %d %d %d", field, rate, octets, count);
            if (count > 131072) begin
                $display("TB FAIL: case %0d has %0d values, more than the bench holds", c, count);
                $finish;
            end
            for (i = 0; i < count; i = i + 1) got = $fscanf(file, "%d", soft[i]);
            if (field == 1) begin
                got = $fscanf(file, "%d %d %d", want_a, want_b, want_c);
            end else begin
                got = $fscanf(file, "%d %d", want_a, want_b);
                for (i = 0; i < octets; i = i + 1) got = $fscanf(file, "%h", expected[i]);
            end
            @(posedge clk);
            while (busy) @(posedge clk);
            free <= c[0];
            is_signal <= field;
            rate_bits <= rate;
            length <= octets;
            frame_start <= 1'b1;
            @(posedge clk);
            frame_start <= 1'b0;
            // Let the chain take its parameters before offering values.
            repeat (2) @(posedge clk);
            running <= 1'b1;
            @(posedge clk);
            while (!finished && cycles < 30 * count + 20000) @(posedge clk);
            repeat (100) @(posedge clk);
            if (!finished || errors != 0 || (field == 0 && received != octets)) begin
                $display("TB case %0d (%0s, rate bits %0d, %0d octets, %0s): %0d octets, %0d errors, %0d of %0d values taken",
                         c, field ? "SIGNAL" : "DATA", rate, octets, free ? "free" : "stalled", received, errors, sent,
                         count);
                total_errors = total_errors + 1;
            end
            running <= 1'b0;
            @(posedge clk);
            if (total_errors > 5) c = cases;
        end
        if (total_errors == 0) $display("TB PASS: %0d fields", cases);
        else $display("TB FAIL: %0d", total_errors);
        $finish;
    end
endmodule
