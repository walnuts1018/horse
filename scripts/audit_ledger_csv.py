"""家計簿の支出CSVを変更せず、移行前の照合値と要確認行を集計する。"""

import argparse
import csv
import json
import re
import sys
from collections import defaultdict
from pathlib import Path


_INTEGER = re.compile(r"-?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)")


def integer(value: str, row: int, column: str) -> int:
    if not _INTEGER.fullmatch(value):
        raise ValueError(f"Record {row}: expected an integer in column {column!r}")
    return int(value.replace(",", ""))


def add(totals: dict, key: str, amount: int) -> None:
    item = totals[key]
    item["rows"] += 1
    item["total_yen"] += amount


def audit(path: Path, share_columns: list[str]) -> dict:
    if len(set(share_columns)) != len(share_columns):
        raise ValueError("Share columns must be distinct")
    required = {"日付", "品目", "額", "支払い方法", "会計ID", "備考", *share_columns}
    totals = defaultdict(lambda: {"rows": 0, "total_yen": 0})
    by_payment = defaultdict(lambda: {"rows": 0, "total_yen": 0})
    by_share = defaultdict(lambda: {"rows": 0, "total_yen": 0})
    with path.open(encoding="utf-8-sig", newline="") as source:
        reader = csv.DictReader(source, strict=True)
        headers = reader.fieldnames or []
        if not required <= set(headers) or len(set(headers)) != len(headers):
            raise ValueError("Required CSV columns are missing or headers are duplicated")
        for index, row in enumerate(reader, 2):
            if None in row or any(value is None for value in row.values()):
                raise ValueError(f"Record {index}: column count differs from header")
            values = {key: value.strip() for key, value in row.items()}
            # 計算列に数式が入った未使用行は、入力列がすべて空なら支出として数えない。
            if not any(values[key] for key in required):
                continue
            if not values["日付"] or not values["品目"]:
                raise ValueError(f"Record {index}: date and item are required")
            amount = integer(values["額"], index, "額")
            payment = values["支払い方法"]
            weights = [
                integer(values[column], index, column) if values[column] else None
                for column in share_columns
            ]
            if any(weight is not None and weight < 0 for weight in weights):
                raise ValueError(f"Record {index}: share weights must be nonnegative")
            if all(weight is not None for weight in weights) and not any(weights):
                raise ValueError(f"Record {index}: share weights cannot all be zero")
            share_key = ":".join("" if weight is None else str(weight) for weight in weights)
            add(totals, "all", amount)
            add(by_payment, payment, amount)
            add(by_share, share_key, amount)
            if not payment:
                add(totals, "missing_payment", amount)
            if not values["会計ID"]:
                add(totals, "missing_purchase_id", amount)
            if None in weights:
                add(totals, "missing_share", amount)
            if "仮登録:要確認" in values["備考"]:
                add(totals, "pending_marker", amount)
            if amount < 0:
                add(totals, "negative_amount", amount)
    return {
        "totals": {
            key: totals[key]
            for key in (
                "all",
                "missing_payment",
                "missing_purchase_id",
                "missing_share",
                "pending_marker",
                "negative_amount",
            )
        },
        "by_payment": dict(by_payment),
        "by_share": dict(by_share),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--share-column", action="append", required=True)
    args = parser.parse_args()
    try:
        report = audit(args.path, args.share_column)
    except (OSError, UnicodeError, csv.Error, ValueError) as error:
        print(error, file=sys.stderr)
        return 1
    print(json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
