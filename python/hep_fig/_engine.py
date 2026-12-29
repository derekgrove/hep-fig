"""The native Rust engine, or stand-ins that raise a clear ``ImportError`` in a checkout where it is not built."""

from __future__ import annotations

from typing import Any

try:
    from ._native import (
        Figure as RenderedFigure,
        __version__,
        available_experiments,
        available_plots,
        render_json,
        render_workflow,
        run_cli,
        run_command,
        schema_json,
        yields_report_html,
    )
except ImportError:
    __version__ = "2.0.0-dev"

    def _missing_native(*_args: Any, **_kwargs: Any) -> Any:
        raise ImportError(
            "hep_fig._native extension is not built/installed; build with maturin or pip install hep-fig"
        )

    class RenderedFigure:  # type: ignore[no-redef]
        """Placeholder when the native Rust extension ``hep_fig._native`` is not built."""

        __init__ = _missing_native

    available_experiments = available_plots = render_json = render_workflow = _missing_native
    run_cli = run_command = schema_json = yields_report_html = _missing_native
