"""Check time units, aggregation and rejection of incomplete benchmark logs."""
import unittest
from itertools import product
from unittest.mock import patch

from bench_tls import summarize


class TlsMeasurements(unittest.TestCase):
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
