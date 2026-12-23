"""Check time units, aggregation and rejection of incomplete benchmark logs."""
import unittest
from itertools import product
from unittest.mock import patch

from bench_tls import summarize
from check_tls_linux import verify
from profile_tls import counters, marked


class TlsMeasurements(unittest.TestCase):
    def test_transfer_probe(self):
        text = marked()
        self.assertEqual(text.count(b"tn_tls_bench_mark("), 3)
        self.assertLess(text.index(b"tn_tls_bench_mark(1)"), text.index(b"while (left > 0)"))
        self.assertLess(text.index(b"tn_tls_bench_mark(0)"), text.index(b"stream.shutdown_write_until"))
        line = "bulk_stats 200 102400 0 500 100000000 1 120000"
        self.assertEqual(counters([line], "gc", True), line)
        with self.assertRaisesRegex(ValueError, "16 KiB"):
            counters([line.replace(" 0 500", " 1 500")], "gc", True)
        with self.assertRaisesRegex(ValueError, "without GC"):
            counters([line], "owned", False)

    def test_linux_gate(self):
        rows = []
        for opt, mode in product(("-O0", "-O2"), ("gc", "owned")):
            rows.append(f"probe {opt} {mode}")
            rows.extend(["bulk_stats 30 128000 0 500 100000000 0 0"] * 2)
        with patch("builtins.print") as output:
            verify(rows, True)
            self.assertEqual(output.call_count, 8)
            old = rows[:-1] + [rows[-1].replace(" 0 500", " 1 500")]
            verify(old, True, baseline=True)
            with self.assertRaisesRegex(ValueError, "16 KiB"):
                verify(old, True)
            with self.assertRaises(ValueError):
                verify(rows[:-3], True)
            with self.assertRaises(ValueError):
                verify(["test result: ok. 9 passed; 0 failed;"] * 3, False)

    def test_matrix(self):
        lines = []
        for opt, mode, profile in product(("-O0", "-O2"), ("gc", "owned"), ("portable", "asm")):
            for trial, scale in enumerate((1, 2, 90), 1):
                lines.append(f"sample {opt} {mode} {profile} {trial}")
                lines.extend([f"full {scale * 1000}", f"resume {scale * 500}"] * 25)
                lines.extend([f"bulk {scale * 1000000}"] * 9)
                lines.append("complete")
        with patch("builtins.print") as output:
            summarize(lines)
            self.assertEqual(output.call_count, 8)
            output.assert_called_with("-O2", "owned", "asm", "2.0 us 1.0 us 2000.00 MiB/s")
        for invalid in [lines[:-1], lines[:-2] + ["complete"], lines + lines,
                        lines[:1] + ["full 0"] + lines[2:]]:
            with self.assertRaises(ValueError):
                summarize(invalid)


if __name__ == "__main__":
    unittest.main()
