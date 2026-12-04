# Limit planes and exclusion contours (KU limits figures)

Clean-room behaviour specification for the mass-plane part of `src/styles/ku/limits.rs`: the mass extremes kept by
`Plane::new`, the gridded limit histogram (`Plane::hist`) and the contour points (`Plane::contour`). Drawing the
figure (colours, palette, axes, texts, smoothing the contour) is outside this spec, and that code is unchanged.
Test vectors come from running the reference implementation as a black box. They are inline below and in full in
`limits_vectors.json`, which comes with this spec but is kept with the clean-room working files, not in the
repository. The reference program `hep-fig-oracle` can be run on any other input.

## 1. Input

A list of mass points. Each point has an integer parent mass MP and daughter mass MC (GeV) and up to four optional upper
limits r on the signal strength: expected (`exp0`), expected +1σ (`exp+1`), expected −1σ (`exp-1`) and observed
(`obs`). The mass splitting is dM = MP − MC. A *limit kind* is one of those four. There are two *planes*: the
**MC plane** (y = MC) and the **dM plane** (y = dM). x is MP in both.

## 2. Mass extremes (`Plane::new`)

Over *all* points, whichever limits they have: the largest MP, the smallest and largest MC, and the smallest and
largest dM, all integers. With no points, each extreme is −1. There is no smallest-MP extreme; the grid always
starts at 0.

## 3. The grid (`Plane::hist`)

For a limit kind and a plane, the result is a fixed-bin 2-D histogram: an x axis, a y axis (each a bin count, a
minimum and a maximum, with equal-width bins), and one real value per cell. The axis type that already exists in
`limits.rs` gives bin centres as `min + i·w + 0.5·w` with w = (max − min) / bins, i from 0.

### 3.1 Axes

| axis | bins | range |
|---|---|---|
| x (both planes) | max MP + 2 | [0, max MP + 1] |
| y, MC plane | max MP + 1 − min MC (note: the largest *parent* mass) | [min MC + 1, max MC + 1] |
| y, dM plane | max dM + 1 − min dM | [min dM + 1, max dM + 1] |

A bin count below 1 becomes 1. Bin widths are generally not 1: with max MP = 30 the x bins are 31/32 wide.

### 3.2 Filling

1. **Interpolation.** Take the points that have this limit kind. Each one gives a node at (MP, y) with
   y = MC (MC plane) or dM (dM plane), and the value 1/r if r > 0, otherwise r itself. Build the linear Delaunay
   interpolator of these nodes, `crate::render::delaunay::Interpolator`, which is not part of this rewrite. Every
   cell's value is the interpolator at the cell's centre. On the **MC plane**, cells whose centre has
   x − y < (min dM) get 0 and are not interpolated. The interpolator returns 0 outside the triangulation and when
   it has no triangles (fewer than 3 nodes, or all on a line).
2. **Fill from the right.** Treat the columns left to right. Within a column, go from the top row down. As soon as a
   cell with value > 0 has been met in this column (including the current cell), every later cell with value ≤ 0
   takes the value of the nearest cell to its right in the same row that has a value > 0. If there is none it stays
   as it is. The columns to the right have not been changed yet when this happens.
3. **Fill from above.** Then treat the rows bottom to top. Within a row, go left to right. As soon as a cell with
   value > 0 has been met in this row (including the current cell), every later cell with value ≤ 0 takes the value
   of the nearest cell above it in the same column that has a value > 0. If there is none it stays as it is. This
   step sees the result of step 2, and the rows above have not been changed by this step yet.
4. **Back to r.** Every value > 0 is replaced by its reciprocal. Values ≤ 0 stay as they are.

So the cells hold r where the plane is covered, 0 where it is not, and possibly negative values where the input had
r ≤ 0.

## 4. Contour points (`Plane::contour`)

The contour of a limit kind on a plane is a list of (x, y) bin centres taken from the grid of section 3. It is
built in two passes, whose points are concatenated in order. A cell is *empty* if its value is ≤ 0. A cell is
*excluded* if 0 < r ≤ 1 and *allowed* if r > 1.

**Pass 1, left edges** (rows bottom to top, at most one point per row). Read the row left to right. A non-empty
cell that comes right after an empty cell *opens* a stretch. Non-empty cells before the first empty cell of the row
never open one.
- If the opening cell is excluded, the row ends there. On the MC plane that cell is recorded. On the dM plane
  nothing is recorded.
- If the opening cell is allowed, the stretch is open. The first excluded cell inside the stretch, before any empty
  cell, is recorded and the row ends. An empty cell closes the stretch, and the search for an opening cell begins
  again after it.

**Pass 2, right edges** (rows top to bottom, at most one point per row). Read the row right to left. Record the first
excluded cell that has at least one allowed cell to its right in the row. Cells in between do not matter, even empty
ones.

The two planes differ only in the first rule of pass 1.

### 4.1 Contours of a given grid

These vectors give the grid directly. They test section 4 alone, with the MC-plane rule and the dM-plane rule.
There are 24 such grids in `limits_vectors.json` → `contour_from_grid`, where each grid is listed column by column
(x-major). In the table, each grid is printed with its top row first.

| # | x axis | y axis | grid (top row first; columns left to right) | points, MC-plane rule | points, dM-plane rule |
|---|---|---|---|---|---|
| 1 | 3 bins over [0, 30] | 2 bins over [1, 5] | 1 1.35 0.45<br>0 2.01 0.94 | (25, 2) (5, 4) | (25, 2) (5, 4) |
| 2 | 4 bins over [0, 40] | 2 bins over [1, 5] | 0 1.59 0.07 -0.5<br>2.36 1.15 0.91 0 | (25, 4) | (25, 4) |
| 3 | 5 bins over [0, 50] | 2 bins over [1, 5] | 2.05 1 0 1.83 0.51<br>1.57 1 2.28 0 1 | (45, 2) (45, 4) (15, 4) (15, 2) | (45, 4) (15, 4) (15, 2) |
| 4 | 6 bins over [0, 60] | 2 bins over [1, 5] | 0 0 0.78 1.74 -0.5 0<br>0 0.7 0 0.03 1.82 0.84 | (15, 2) (25, 4) (25, 4) (35, 2) | (25, 4) (35, 2) |
| 5 | 7 bins over [0, 70] | 2 bins over [1, 5] | 1.93 0 1.67 0 0 1.66 0.42<br>0.5 0 2.06 1.38 2.33 0.69 1.97 | (55, 2) (65, 4) (55, 2) | (55, 2) (65, 4) (55, 2) |
| 6 | 3 bins over [0, 30] | 3 bins over [1, 7] | 1.45 1.65 2.01<br>0 2.01 -0.5<br>1 0.26 2.31 | (15, 2) | (15, 2) |
| 7 | 4 bins over [0, 40] | 3 bins over [1, 7] | 1.83 1.65 0.07 1.51<br>0.4 0.35 2.32 1.68<br>0 1.8 0 0 | (25, 6) (15, 4) | (25, 6) (15, 4) |
| 8 | 5 bins over [0, 50] | 3 bins over [1, 7] | 0.34 0.34 2.37 1.16 0<br>0.24 1.09 0 0 1.41<br>0.58 1.32 1.81 0.73 1.48 | (15, 6) (5, 4) (35, 2) | (15, 6) (5, 4) (35, 2) |
| 9 | 6 bins over [0, 60] | 3 bins over [1, 7] | 0 0.49 0.89 0.6 1 1.61<br>1.46 0.37 0 0 0.33 0<br>0.59 2.28 1.67 0.01 1.78 1.2 | (45, 4) (15, 6) (45, 6) (35, 2) | (45, 6) (35, 2) |
| 10 | 7 bins over [0, 70] | 3 bins over [1, 7] | 0.88 0 0 1.08 0.98 0 2.29<br>0.28 0 1.29 1.53 1 0 0.57<br>0.77 1.08 1.14 0.29 0.42 0.66 0.27 | (45, 4) (45, 6) (45, 6) (5, 4) (5, 2) | (45, 4) (45, 6) (45, 6) (5, 4) (5, 2) |

## 5. End-to-end vectors

Axes and the number of non-zero cells (limit `exp0`) for each input in `limits_vectors.json` → `planes`. For every
limit kind and plane, that file also has the contour points and the non-zero cells, either all of them as
`[column, row, value]` (0-based) or, for the large `dense_grid` input, a sample. For the small inputs it also has
the grid right after step 1 of section 3.2 (`interpolated_cells`, non-zero cells only), so that steps 2 to 4 can be
tested on their own.

| case | points | extremes | x axis (both planes) | MC-plane y axis | dM-plane y axis | non-zero cells, MC plane (exp0) | non-zero cells, dM plane (exp0) |
|---|---|---|---|---|---|---|---|
| small_grid | 20 | max MP 30, min MC 2, max MC 28, min dM 2, max dM 8 | 32 bins over [0, 31] | 29 bins over [3, 29] | 7 bins over [3, 9] | 347 | 126 |
| small_grid_hole_missing_negative | 19 | max MP 30, min MC 2, max MC 28, min dM 2, max dM 8 | 32 bins over [0, 31] | 29 bins over [3, 29] | 7 bins over [3, 9] | 347 | 126 |
| single_point | 1 | max MP 12, min MC 9, max MC 9, min dM 3, max dM 3 | 14 bins over [0, 13] | 4 bins over [10, 10] | 1 bins over [4, 4] | 0 | 0 |
| one_column | 3 | max MP 20, min MC 10, max MC 18, min dM 2, max dM 10 | 22 bins over [0, 21] | 11 bins over [11, 19] | 9 bins over [3, 11] | 0 | 0 |
| crossing | 24 | max MP 40, min MC 5, max MC 37, min dM 3, max dM 15 | 42 bins over [0, 41] | 36 bins over [6, 38] | 13 bins over [4, 16] | 490 | 252 |
| dense_grid | 130 | max MP 500, min MC 50, max MC 497, min dM 3, max dM 150 | 502 bins over [0, 501] | 451 bins over [51, 498] | 148 bins over [4, 151] | 89827 | 44247 |
| real_datacards_Limits | 4 | max MP 300, min MC 250, max MC 280, min dM 20, max dM 50 | 302 bins over [0, 301] | 51 bins over [251, 281] | 31 bins over [21, 51] | 0 | 0 |

`small_grid` input:

| MP | MC | exp0 | exp+1 | exp-1 | obs |
|---|---|---|---|---|---|
| 10 | 8 | 0.26 | 0.364 | 0.182 | 0.286 |
| 10 | 6 | 0.32 | 0.448 | 0.224 | 0.352 |
| 10 | 4 | 0.38 | 0.532 | 0.266 | 0.418 |
| 10 | 2 | 0.44 | 0.616 | 0.308 | 0.484 |
| 15 | 13 | 0.51 | 0.714 | 0.357 | 0.561 |
| 15 | 11 | 0.57 | 0.798 | 0.399 | 0.627 |
| 15 | 9 | 0.63 | 0.882 | 0.441 | 0.693 |
| 15 | 7 | 0.69 | 0.966 | 0.483 | 0.759 |
| 20 | 18 | 0.76 | 1.064 | 0.532 | 0.836 |
| 20 | 16 | 0.82 | 1.148 | 0.574 | 0.902 |
| 20 | 14 | 0.88 | 1.232 | 0.616 | 0.968 |
| 20 | 12 | 0.94 | 1.316 | 0.658 | 1.034 |
| 25 | 23 | 1.01 | 1.414 | 0.707 | 1.111 |
| 25 | 21 | 1.07 | 1.498 | 0.749 | 1.177 |
| 25 | 19 | 1.13 | 1.582 | 0.791 | 1.243 |
| 25 | 17 | 1.19 | 1.666 | 0.833 | 1.309 |
| 30 | 28 | 1.26 | 1.764 | 0.882 | 1.386 |
| 30 | 26 | 1.32 | 1.848 | 0.924 | 1.452 |
| 30 | 24 | 1.38 | 1.932 | 0.966 | 1.518 |
| 30 | 22 | 1.44 | 2.016 | 1.008 | 1.584 |

Its `exp0` dM-plane grid after section 3 (rows: 0-based row index, top row first; columns: 0-based column
index; only columns with a non-zero cell shown; 6 decimals here, full precision in the file):

| row \ column | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 30 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 5 | 0.437045 | 0.475151 | 0.514125 | 0.560065 | 0.61502 | 0.681392 | 0.722672 | 0.7639 | 0.810115 | 0.862283 | 0.921631 | 0.967878 | 1.010217 | 1.05643 | 1.107074 | 1.162817 | 1.211875 | 1.255054 | 1.301215 | 1.350903 | 1.404535 |
| 4 | 0.409519 | 0.446516 | 0.490862 | 0.542105 | 0.59343 | 0.654991 | 0.694749 | 0.739645 | 0.790215 | 0.839773 | 0.895962 | 0.940169 | 0.985292 | 1.034963 | 1.084123 | 1.137523 | 1.184427 | 1.229666 | 1.278499 | 1.327694 | 1.379464 |
| 3 | 0.385255 | 0.417824 | 0.456408 | 0.502842 | 0.559795 | 0.63056 | 0.667324 | 0.70864 | 0.75541 | 0.80879 | 0.870287 | 0.913472 | 0.95601 | 1.002704 | 1.054192 | 1.111255 | 1.158194 | 1.201416 | 1.247988 | 1.298317 | 1.352875 |
| 2 | 0.356233 | 0.383904 | 0.416235 | 0.457511 | 0.520784 | 0.603414 | 0.643664 | 0.689667 | 0.735608 | 0.786132 | 0.844109 | 0.889042 | 0.934928 | 0.981768 | 1.031076 | 1.085599 | 1.130352 | 1.171483 | 1.215721 | 1.267283 | 1.324863 |
| 1 | 0.331278 | 0.358621 | 0.396369 | 0.442998 | 0.502061 | 0.578421 | 0.615304 | 0.657211 | 0.705244 | 0.760851 | 0.81946 | 0.861741 | 0.904784 | 0.952353 | 1.005202 | 1.061101 | 1.103817 | 1.147059 | 1.19403 | 1.245011 | 1.30054 |
| 0 | 0.306163 | 0.344715 | 0.383768 | 0.427316 | 0.482014 | 0.552077 | 0.592988 | 0.635745 | 0.680584 | 0.732228 | 0.792353 | 0.838169 | 0.88263 | 0.92784 | 0.977932 | 1.033741 | 1.082199 | 1.127641 | 1.173003 | 1.222168 | 1.275634 |

Contours of `small_grid` (the MC-plane `exp0` contour is the 42-point list; the others in the file):

exp0/mc_plane (limit `exp0`, mc plane), 42 points:

| # | x | y |
|---|---|---|
| 1 | 10.171875 | 3.448275862069 |
| 2 | 10.171875 | 4.344827586207 |
| 3 | 10.171875 | 5.241379310345 |
| 4 | 10.171875 | 6.137931034483 |
| 5 | 10.171875 | 7.034482758621 |
| 6 | 10.171875 | 7.931034482759 |
| 7 | 11.140625 | 8.827586206897 |
| 8 | 12.109375 | 9.724137931034 |
| 9 | 13.078125 | 10.620689655172 |
| 10 | 14.046875 | 11.51724137931 |
| 11 | 15.015625 | 12.413793103448 |
| 12 | 15.984375 | 13.310344827586 |
| 13 | 16.953125 | 14.206896551724 |
| 14 | 17.921875 | 15.103448275862 |
| 15 | 18.890625 | 16 |
| 16 | 19.859375 | 16.896551724138 |
| 17 | 19.859375 | 17.793103448276 |
| 18 | 20.828125 | 18.689655172414 |
| 19 | 21.796875 | 19.586206896552 |
| 20 | 22.765625 | 20.48275862069 |
| 21 | 23.734375 | 21.379310344828 |
| 22 | 23.734375 | 21.379310344828 |
| 23 | 23.734375 | 20.48275862069 |
| 24 | 23.734375 | 19.586206896552 |
| 25 | 22.765625 | 18.689655172414 |
| 26 | 22.765625 | 17.793103448276 |
| 27 | 22.765625 | 16.896551724138 |
| 28 | 21.796875 | 16 |
| 29 | 21.796875 | 15.103448275862 |
| 30 | 20.828125 | 14.206896551724 |
| 31 | 20.828125 | 13.310344827586 |
| 32 | 20.828125 | 12.413793103448 |
| 33 | 20.828125 | 11.51724137931 |
| 34 | 20.828125 | 10.620689655172 |
| 35 | 20.828125 | 9.724137931034 |
| 36 | 20.828125 | 8.827586206897 |
| 37 | 20.828125 | 7.931034482759 |
| 38 | 20.828125 | 7.034482758621 |
| 39 | 20.828125 | 6.137931034483 |
| 40 | 20.828125 | 5.241379310345 |
| 41 | 20.828125 | 4.344827586207 |
| 42 | 20.828125 | 3.448275862069 |

exp0/dm_plane (limit `exp0`, dm plane), 6 points:

| # | x | y |
|---|---|---|
| 1 | 20.828125 | 7.714285714286 |
| 2 | 21.796875 | 6.857142857143 |
| 3 | 21.796875 | 6 |
| 4 | 22.765625 | 5.142857142857 |
| 5 | 22.765625 | 4.285714285714 |
| 6 | 23.734375 | 3.428571428571 |

obs/dm_plane (limit `obs`, dm plane), 6 points:

| # | x | y |
|---|---|---|
| 1 | 18.890625 | 7.714285714286 |
| 2 | 19.859375 | 6.857142857143 |
| 3 | 19.859375 | 6 |
| 4 | 20.828125 | 5.142857142857 |
| 5 | 21.796875 | 4.285714285714 |
| 6 | 21.796875 | 3.428571428571 |

Notes on the other inputs:
- `single_point` and `one_column`: the interpolator has no triangles, so every cell is 0 and every contour is empty.
- `real_datacards_Limits` (four real points, all at MP = 300) is the same: one column.
- `small_grid_hole_missing_negative`: a point missing, `obs` missing at MP = 25 (those points are left out of the
  `obs` grids, but still count for the extremes), and an `exp+1` limit of −1.

## 6. End-to-end check

`hep-fig-oracle limits <file> --format svg --out <dir>` draws both canvases. The SVGs it wrote for the three inputs
in `fixtures/` (`dense_grid_Limits.json`, `crossing_Limits.json`, `four_points_Limits.json`) come with the vectors
as `oracle_svg/limits/`. A finished implementation should give byte-identical SVGs.
