import unittest
from unittest.mock import patch

import history


class History(unittest.TestCase):
    def test_only_reviewed_location_multiset_is_accepted(self):
        row = dict(Commit=history.SNAPSHOT, File="tests/example", RuleID="example", StartLine=3, EndLine=4)
        with patch.object(history, "REVIEW", history.fingerprint([row])):
            history.check(10, [row])
            for changed in (dict(Commit="1" * 40), dict(File="another"), dict(StartLine=4),
                            dict(EndLine=5), dict(RuleID="different")):
                with self.subTest(changed=changed), self.assertRaises(ValueError):
                    history.check(10, [{**row, **changed}])
            for code, rows in ((0, []), (1, [row]), (10, []), (10, [row, row])):
                with self.assertRaises(ValueError):
                    history.check(code, rows)


if __name__ == "__main__":
    unittest.main()
