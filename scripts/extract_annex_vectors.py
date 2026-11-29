#!/usr/bin/env python3
"""Extract test vectors from a local copy of IEEE Std 802.11-2016: Annex I (the OFDM encoding example) and parts of
Annex J (security).

The tables are IEEE's text, so they are not stored in this repository. This writes them to `reference/vectors/`,
which git ignores; the tests that need them are skipped when they are absent.

    scripts/extract_annex_vectors.py <802.11-2016.pdf> [output directory]

Needs `pdftotext` (poppler-utils).
"""

import re
import subprocess
import sys
from pathlib import Path

CAPTION = re.compile(r"^\s*Table (I-\d+)—")
NUMBER = r"-?\d+(?:\.\d+)?"


def sections(text):
    """Lines of each Annex I table, from its caption to the next caption of another table."""
    found = {}
    current = None
    for line in text.splitlines():
        match = CAPTION.match(line)
        if match and "...." not in line:
            current = match.group(1)
            found.setdefault(current, [])
            continue
        if re.match(r"^I\.\d+(\.\d+)* ", line) and current is not None:
            current = None
        if current is not None:
            # The text uses the en dash as a minus sign.
            found[current].append(line.replace("–", "-"))
    return found


def complex_rows(lines):
    """Rows of `index re im` groups."""
    values = {}
    group = re.compile(rf"(-?\d+)\s+({NUMBER})\s+({NUMBER})(?=\s|$)")
    for line in lines:
        if not re.match(r"^\s*-?\d+\s", line):
            continue
        for index, re_part, im_part in group.findall(line):
            values[int(index)] = (float(re_part), float(im_part))
    return values


def bit_rows(lines):
    """Rows of `index bit` pairs."""
    values = {}
    for line in lines:
        if not re.match(r"^\s*\d+\s+[01](\s|$)", line):
            continue
        for index, bit in re.findall(r"(\d+)\s+([01])(?=\s|$)", line):
            values[int(index)] = int(bit)
    return values


def octet_rows(lines, count, msb_first):
    """Rows of `first-last` followed by `count` binary octets."""
    values = {}
    for line in lines:
        match = re.match(rf"^\s*(\d+)-(\d+)\s+((?:[01]{{8}}\s+){{1,{count}}})", line)
        if not match:
            continue
        start = int(match.group(1))
        octets = match.group(3).split()
        for n, octet in enumerate(octets):
            bits = octet[::-1] if msb_first else octet
            for i, bit in enumerate(bits):
                values[start + 8 * n + i] = int(bit)
    return values


def coded_rows(lines):
    """Table I-16: a start index, four binary octets (first bit leftmost) and their hex values."""
    values = {}
    for line in lines:
        match = re.match(r"^\s*(\d{4})\s+((?:[01]{8}\s+){1,4})", line)
        if not match:
            continue
        start = int(match.group(1))
        bits = "".join(match.group(2).split())
        for i, bit in enumerate(bits):
            values[start + i] = int(bit)
    return values


def hex_after(block, label, count):
    """`count` octets written in hexadecimal after `label`, possibly over several lines."""
    match = re.search(rf"{label}\s*((?:(?:0x)?[0-9a-fA-F]{{2}}(?:[-\s]*))+)", block)
    if not match:
        raise SystemExit(f"{label!r} not found")
    digits = re.sub(r"0x|[-\s]", "", match.group(1))
    if len(digits) < 2 * count:
        raise SystemExit(f"{label!r}: only {len(digits) // 2} of {count} octets")
    return digits[: 2 * count].lower()


def between(text, start, end):
    """The text of the body (not the table of contents) from the heading `start` to the heading `end`."""
    for match in re.finditer(rf"^{start}[^\n.]*(?:\n|$)", text, flags=re.M):
        stop = re.search(rf"^{end}", text[match.end() :], flags=re.M)
        if stop:
            return text[match.start() : match.end() + stop.start()]
    raise SystemExit(f"section {start!r} not found")


def security_vectors(text, out):
    # Page furniture falls in the middle of vectors.
    noise = re.compile(r"Copyright ©|IEEE Std 802\.11-2016|IEEE Standard for Information|Part 11: Wireless|^\s*\d{4}\s*$")
    text = "\n".join(l for l in text.splitlines() if l.strip() and not noise.search(l))

    # J.3.2, PRF: key, prefix, data and 64 octets of output per case.
    prf = between(text, r"J\.3\.2 PRF test vectors", r"J\.4 ")
    lines = []
    for case in re.split(r"Test case \d", prf)[1:]:

        def field(name, case=case):
            value = re.search(rf"^{name}\s+(.*)$", case, flags=re.M).group(1).strip()
            if value.startswith("0x") and "repeated" in value:
                byte, times = re.match(r"0x([0-9a-f]{2}) repeated (\d+)", value).groups()
                return byte * int(times)
            if value.startswith("0x"):
                return value[2:]
            return value.strip('“”"').encode().hex()

        output = "".join(re.findall(r"0x([0-9a-f]{32})", case.split("PRF-512")[1]))
        lines.append(f"{field('Key')} {field('Prefix')} {field('Data')} {output[:128]}")
    (out / "prf.txt").write_text("\n".join(lines) + "\n")

    # J.4.2, pass-phrase to PSK.
    psk = between(text, r"J\.4\.2 Test vectors", r"J\.5 ")
    lines = []
    for case in re.split(r"Test case \d", psk)[1:]:
        phrase = re.search(r"passPhrase = [“\"](.*?)[”\"]", case).group(1)
        ssid = "".join(re.findall(r"‘(.)’", case.split("ssid =")[1].split("PSK =")[0]))
        key = re.sub(r"\s", "", case.split("PSK =")[1])[:64]
        lines.append(f"{phrase} {ssid} {key}")
    (out / "psk.txt").write_text("\n".join(lines) + "\n")

    # J.6.4, one CCMP-128 MPDU: the key, the plaintext frame's parts and the encrypted frame with its FCS.
    ccmp = between(text, r"J\.6\.4 CCMP test vectors", r"=+ CCMP 256")
    encrypted = ccmp.split("Encrypted MPDU with FCS")[1]
    vector = {
        "tk": hex_after(ccmp, r"TK =", 16),
        "pn": re.search(r"PN = \d+\s*\(0x([0-9A-Fa-f]+)\)", ccmp).group(1).lower(),
        "header": hex_after(ccmp, r"(?<!Muted )802\.11 Header =", 24),
        "plaintext": hex_after(ccmp, r"Plaintext Data =", 20),
        "encrypted": re.sub(r"\s", "", re.match(r"[^\n]*((?:\s*(?:[0-9a-f]{2}[ \t]*)+)+)", encrypted).group(1)),
    }
    (out / "ccmp.txt").write_text("".join(f"{k} {v}\n" for k, v in vector.items()))

    # J.7, pairwise key derivation: the inputs and the temporal key.
    j7 = between(text, r"J\.7\.1 General", r"J\.8 ")
    inputs = j7.split("J.7.2")[0]
    vector = {
        "pmk": hex_after(inputs, r"\n\s*PMK\s", 32),
        "aa": hex_after(inputs, r"\n\s*AA\s", 6),
        "spa": hex_after(inputs, r"\n\s*SPA\s", 6),
        "snonce": hex_after(inputs, r"\n\s*SNonce\s", 32),
        "anonce": hex_after(inputs, r"\n\s*ANonce\s", 32),
    }
    tkip = j7.split("J.7.3")[1]
    vector["kck"] = hex_after(tkip, r"\n\s*KCK\s", 16)
    vector["kek"] = hex_after(tkip, r"\n\s*KEK\s", 16)
    vector["tk"] = hex_after(j7.split("J.7.2")[1], r"\n\s*TK\s", 16)
    (out / "ptk.txt").write_text("".join(f"{k} {v}\n" for k, v in vector.items()))


def dense(name, values, first, count):
    wanted = range(first, first + count)
    missing = [i for i in wanted if i not in values]
    if missing:
        raise SystemExit(f"{name}: {len(missing)} of {count} entries not found, first {missing[:5]}")
    return [values[i] for i in wanted]


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    pdf = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) == 3 else Path(__file__).resolve().parent.parent / "reference" / "vectors"
    text = subprocess.run(["pdftotext", "-layout", str(pdf), "-"], check=True, capture_output=True, text=True).stdout
    tables = sections(text)
    out.mkdir(parents=True, exist_ok=True)

    def table(name):
        if name not in tables:
            raise SystemExit(f"Table {name} not found: is this IEEE Std 802.11-2016?")
        return tables[name]

    # Table I-1: the PSDU, five octets per row.
    psdu = {}
    for line in table("I-1"):
        match = re.match(r"^\s*(\d+)\.\.\.(\d+)\s+(.*)$", line)
        if match:
            start = int(match.group(1))
            for n, value in enumerate(re.findall(r"0x([0-9A-Fa-f]{2})", match.group(3))):
                psdu[start + n] = int(value, 16)
    (out / "psdu.hex").write_text("".join(f"{b:02x}\n" for b in dense("I-1", psdu, 1, 100)))

    def write_bits(file, name, values, count):
        (out / file).write_text("".join(f"{b}\n" for b in dense(name, values, 0, count)))

    # SIGNAL field: 24 bits, coded and interleaved 48. Table I-7 has a text column between the pairs.
    signal = {}
    for line in table("I-7"):
        for index, bit in re.findall(r"(?:^|\s)(\d{1,2})\s+([01])\s+(?=[A-Z—])", line):
            signal[int(index)] = int(bit)
    write_bits("signal_bits.txt", "I-7", signal, 24)
    write_bits("signal_coded.txt", "I-8", bit_rows(table("I-8")), 48)
    write_bits("signal_interleaved.txt", "I-9", bit_rows(table("I-9")), 48)

    # DATA field: 6 symbols of 144 data bits, 192 coded bits.
    write_bits("data_bits.txt", "I-13", octet_rows(table("I-13"), 3, msb_first=True), 864)
    write_bits("scrambled_bits.txt", "I-15", octet_rows(table("I-15"), 3, msb_first=False), 864)
    write_bits("coded_bits.txt", "I-16", coded_rows(table("I-16")), 1152)
    write_bits("interleaved_symbol1.txt", "I-19", bit_rows(table("I-19")), 192)

    # The whole packet: preamble, SIGNAL and six DATA symbols, 881 samples. Neighbouring sections share a sample.
    packet = {}
    for number in range(22, 31):
        packet.update(complex_rows(table(f"I-{number}")))
    samples = dense("I-22..I-30", packet, 0, 881)
    (out / "packet.txt").write_text("".join(f"{r} {i}\n" for r, i in samples))
    security_vectors(text, out)
    print(f"wrote the vectors to {out}")


if __name__ == "__main__":
    main()
