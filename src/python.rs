//! PyO3 native extension module (`hep_fig._native`), gated behind the optional `python` feature.
//!
//! Exposes a zero-overhead [`PyFigure`] wrapper for in-memory PNG/PDF/SVG rendering and Jupyter
//! rich display (`_repr_png_`), JSON-driven plot renderers for the full catalogue, schema lookup,
//! and the shared CLI runner backing the `hep-fig` console script installed via `pip`.

use std::path::PathBuf;

use pyo3::exceptions::{PyIndexError, PyKeyError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

use crate::cli;
use crate::cmd;
use crate::plots;
use crate::render::canvas::{pages_to_pdf, save_pages};
use crate::render::Canvas;

/// A rendered `hep-fig` publication figure (one or more vector pages).
#[pyclass(name = "Figure", frozen)]
pub struct PyFigure {
    pages: Vec<Canvas>,
    kind: String,
}

impl PyFigure {
    fn page_at(&self, page: usize) -> PyResult<&Canvas> {
        self.pages.get(page).ok_or_else(|| {
            PyIndexError::new_err(format!(
                "page {page} out of range (figure has {} page(s))",
                self.pages.len()
            ))
        })
    }
}

#[pymethods]
impl PyFigure {
    /// Number of pages in this figure.
    #[getter]
    fn num_pages(&self) -> usize {
        self.pages.len()
    }

    /// Plot kind that produced this figure (e.g. `"brazil"`, `"nll"`, `"overlay"`).
    #[getter]
    fn kind(&self) -> &str {
        &self.kind
    }

    fn __len__(&self) -> usize {
        self.pages.len()
    }

    fn __repr__(&self) -> String {
        format!("Figure(kind={:?}, pages={})", self.kind, self.pages.len())
    }

    /// Save this figure to `.pdf`, `.png`, or `.svg` (inferred from file extension).
    /// Accepts `str` or `os.PathLike` (e.g. `pathlib.Path`).
    /// Returns the list of written file paths.
    #[pyo3(signature = (path, dpi = 200.0))]
    fn save(&self, py: Python<'_>, path: PathBuf, dpi: f64) -> PyResult<Vec<String>> {
        let written = py
            .detach(|| save_pages(&self.pages, &path, dpi))
            .map_err(PyValueError::new_err)?;
        Ok(written
            .into_iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect())
    }

    /// Render a single page to PNG bytes in memory.
    #[pyo3(signature = (dpi = 200.0, page = 0))]
    fn to_png<'py>(&self, py: Python<'py>, dpi: f64, page: usize) -> PyResult<Bound<'py, PyBytes>> {
        let canvas = self.page_at(page)?;
        let bytes = py
            .detach(|| canvas.to_png(dpi))
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Render the full figure (single or multi-page) to PDF bytes in memory.
    fn to_pdf<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = py
            .detach(|| pages_to_pdf(&self.pages))
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Render a single page to a self-contained SVG string with font paths outlined.
    #[pyo3(signature = (page = 0))]
    fn to_svg(&self, py: Python<'_>, page: usize) -> PyResult<String> {
        let canvas = self.page_at(page)?;
        py.detach(|| canvas.to_svg_outlined())
            .map_err(PyValueError::new_err)
    }

    /// IPython / Jupyter rich display hook (pixel-identical PNG with embedded fonts).
    fn _repr_png_<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.to_png(py, 150.0, 0)
    }
}

/// Render any JSON-driven standard plot (`brazil`, `nll`, `matrix`, `overlay`, `forest`, `gof`,
/// `eff`, `roc`, `massfit`, `spectrum`, `hist`, `hist2d`, `figure`, `points`, or unified archetypes
/// `dist1d`, `plane2d`, `curve1d`, `table2d`, `summary1d`) from a JSON specification string into an
/// in-memory [`PyFigure`].
#[pyfunction]
fn render_json(py: Python<'_>, kind: &str, json_spec: &str) -> PyResult<PyFigure> {
    let k = kind.to_ascii_lowercase();
    let canvas = py
        .detach(|| match k.as_str() {
            "points" => cmd::points::draw_json(json_spec).map(|(c, _)| c),
            other => cmd::plots::draw_json(other, json_spec),
        })
        .map_err(PyValueError::new_err)?;
    Ok(PyFigure {
        pages: vec![canvas],
        kind: k,
    })
}

/// Render any Combine/ROOT workflow command (`stack`, `limits`, `impacts`, `tables`, `cutflow2d`,
/// `significance`, `zscore`, `points`, or `yields3d`) directly into an in-memory multi-page
/// [`PyFigure`] without writing temporary files to disk.
#[pyfunction]
fn render_workflow(py: Python<'_>, kind: &str, args: Vec<String>) -> PyResult<PyFigure> {
    let k = kind.to_ascii_lowercase();
    let pages = py
        .detach(|| cmd::render_workflow(&k, &args))
        .map_err(PyValueError::new_err)?;
    Ok(PyFigure { pages, kind: k })
}

/// Render `hep-fig yields3d` arguments directly into a self-contained interactive 3D HTML string
/// (or an embeddable HTML fragment when `--embed` is included in `args`).
#[pyfunction]
fn yields3d_html(py: Python<'_>, args: Vec<String>) -> PyResult<String> {
    py.detach(|| cmd::yields3d::render_html_from_args(&args))
        .map_err(PyValueError::new_err)
}

/// Execute the `hep-fig` CLI in-process (printing errors to stderr and returning the exit code).
#[pyfunction]
fn run_cli(py: Python<'_>, args: Vec<String>) -> i32 {
    match py.detach(|| cli::run(&args)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("hep-fig: {e}");
            1
        }
    }
}

/// Execute any `hep-fig` CLI command quietly and return the list of written output file paths.
#[pyfunction]
fn run_command(py: Python<'_>, args: Vec<String>) -> PyResult<Vec<String>> {
    let files = py
        .detach(|| cli::run_collect(&args, true))
        .map_err(PyValueError::new_err)?;
    Ok(files
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// Return all supported figure names in the `hep-fig` catalogue.
#[pyfunction]
fn available_plots() -> Vec<&'static str> {
    plots::SCHEMA_NAMES.to_vec()
}

/// Return all supported collaboration / publication theme presets (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).
#[pyfunction]
fn available_experiments() -> Vec<&'static str> {
    plots::Experiment::ALL.to_vec()
}

/// Return the raw JSON schema and CLI usage string for `name`.
#[pyfunction]
fn schema_json(name: &str) -> PyResult<&'static str> {
    plots::schema(name).ok_or_else(|| {
        PyKeyError::new_err(format!(
            "unknown figure '{name}'; available figures: {}",
            plots::SCHEMA_NAMES.join(", ")
        ))
    })
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<PyFigure>()?;
    m.add_function(wrap_pyfunction!(render_json, m)?)?;
    m.add_function(wrap_pyfunction!(render_workflow, m)?)?;
    m.add_function(wrap_pyfunction!(yields3d_html, m)?)?;
    m.add_function(wrap_pyfunction!(run_cli, m)?)?;
    m.add_function(wrap_pyfunction!(run_command, m)?)?;
    m.add_function(wrap_pyfunction!(available_plots, m)?)?;
    m.add_function(wrap_pyfunction!(available_experiments, m)?)?;
    m.add_function(wrap_pyfunction!(schema_json, m)?)?;
    Ok(())
}
