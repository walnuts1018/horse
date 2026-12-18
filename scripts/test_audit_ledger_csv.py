import csv
import tempfile
import unittest
from pathlib import Path

from audit_ledger_csv import audit


class AuditLedgerCsvTest(unittest.TestCase):
    def test_counts_source_rows_and_signed_yen_without_changing_the_csv(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "ledger.csv"
            with path.open("w", encoding="utf-8-sig", newline="") as file:
                csv.writer(file).writerows(
                    [
                        ["日付", "品目", "額", "支払い方法", "会計ID", "備考", "A", "B", "年月"],
                        ["2026-04-01", "品目1", "1,201", "共有", "one", "", 1, 2, "2026-04"],
                        ["2026-04-01", "割引", "-200", "", "one", "仮登録:要確認", 1, 2, "2026-04"],
                        ["2026-04-03", "個人分", 50, "現金", "", "", 1, 0, "2026-04"],
                        ["", "", "", "", "", "", "", "", "formula"],
                    ]
                )
            original = path.read_bytes()
            result = audit(path, ["A", "B"])
            self.assertEqual(result["totals"]["all"], {"rows": 3, "total_yen": 1051})
            self.assertEqual(result["totals"]["missing_payment"], {"rows": 1, "total_yen": -200})
            self.assertEqual(result["totals"]["pending_marker"], {"rows": 1, "total_yen": -200})
            self.assertEqual(result["by_share"]["1:2"], {"rows": 2, "total_yen": 1001})
            self.assertEqual(path.read_bytes(), original)

    def test_invalid_amount_is_not_silently_dropped(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "ledger.csv"
            path.write_text(
                "日付,品目,額,支払い方法,会計ID,備考,A,B\n2026-04-01,品目,1.25,現金,, ,1,2\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "Record 2"):
                audit(path, ["A", "B"])
