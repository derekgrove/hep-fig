"""Console entry point for the ``hep-fig`` CLI installed via pip."""

from __future__ import annotations

import sys

from ._native import run_cli


def main(argv: list[str] | None = None) -> None:
    args = sys.argv[1:] if argv is None else argv
    sys.exit(run_cli(args))


if __name__ == "__main__":
    main()
