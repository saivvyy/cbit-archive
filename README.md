<div align="center">
  <img src="frontend/public/branding/logo-symbol.svg" alt="CBIT Archive Logo" width="84" />
  <h1>CBIT Archive</h1>
  <p>
    <strong>Past Question Paper Archive &amp; Search Platform for Chaitanya Bharathi Institute of Technology (CBIT)</strong>
  </p>
  <p>
    <a href="#development">Development</a>
    ·
    <a href="https://github.com/saivvyy/cbit-archive/issues">Report Bug / Request Feature</a>
    ·
    <a href=".github/CONTRIBUTING.md">Contributing</a>
    ·
    <a href="LICENSE">GPL-3.0 License</a>
  </p>
</div>

---

## Table of Contents

- [About The Project](#about-the-project)
- [Tech Stack](#tech-stack)
- [Development](#development)
  - [Prerequisites](#prerequisites)
  - [1. Environment & Database](#1-environment--database)
  - [2. Backend (Rust / Axum)](#2-backend-rust--axum)
  - [3. Frontend (React / TypeScript / Vite)](#3-frontend-react--typescript--vite)
  - [4. Subject Catalogue & Curriculum](#4-subject-catalogue--curriculum)
- [Contributing](#contributing)
- [License & Acknowledgments](#license--acknowledgments)

---

## About The Project

**CBIT Archive** is a full-stack question paper search, archival, and automated metadata extraction platform tailored for **Chaitanya Bharathi Institute of Technology (CBIT)**.

### Key Features
- **Fast Search & Filtering**: Filter past question papers by course code, course title, department (`CSE`, `CSM`, `CET`, `IT`, `AIDS`, `ECE`, `EEE`, `MECH`, `CIVIL`, `CHEM`, `BIOTECH`), regulation (`R22`, `R22A`, `R20`, etc.), semester, examination type (`Mid 1`, `Mid 2`, `SEE`, `Supplementary`), and year.
- **Vision AI + Browser OCR Metadata Extraction**: Multi-provider zero-cost Vision AI pipeline (Gemini, GLM, Groq) using PDF first-page rendering with browser OCR (`tesseract.js`) supplementation.
- **CBIT Branch & Curriculum Normalization**: Canonicalizes CBIT branch variants (e.g., `AI&DS` → `AIDS`, `CSE (IoT, CSBCT)` → `CET`, `CSE (AI&ML)` → `CSM`) and validates against the CBIT subject catalogue.
- **Private Cloud Storage & Deduplication**: Rust/Axum backend backed by Supabase PostgreSQL (`sqlx`) and private Supabase Storage (`question-papers` bucket) with SHA-256 deduplication and PDF watermarking.
- **Admin Moderation Workflow**: GitHub OAuth-authenticated admin dashboard for reviewing, editing, approving, soft-deleting (with storage cleanup), and restoring question papers.

---

## Tech Stack

| Layer | Technologies |
| --- | --- |
| **Frontend** | React 18, TypeScript, Vite, SCSS, `pdfjs-dist`, `pdf-lib`, `tesseract.js` |
| **Backend** | Rust, Axum, SQLx, PostgreSQL (Supabase), Supabase Storage |
| **Configuration** | `config/programmes.json`, `config/regulations.json`, `backend/.env.template` |

---

## Development

### Prerequisites
- **Rust** (stable toolchain via `rustup`)
- **Node.js** (v22+ recommended for native `--experimental-strip-types` test runner) and **pnpm**
- **PostgreSQL** (local instance or Supabase PostgreSQL)

### 1. Environment & Database
Copy the backend environment template and fill in your local configuration:

```bash
cd backend
cp .env.template .env
```

Configure `DATABASE_URL` (or `DB_*` fields), `JWT_SECRET`, GitHub OAuth credentials, and optional Supabase Storage (`SUPABASE_URL`, `SUPABASE_SERVICE_ROLE_KEY`, `SUPABASE_STORAGE_BUCKET=question-papers`) and Vision AI keys in `backend/.env`. Schema migrations run automatically on backend startup.

### 2. Backend (Rust / Axum)
```bash
cd backend
cargo test
cargo run
```
The backend API server starts on `http://localhost:8080` by default.

### 3. Frontend (React / TypeScript / Vite)
```bash
cd frontend
pnpm install
pnpm test
pnpm dev
```
The frontend dev server runs on `http://localhost:5173` and connects to `VITE_BACKEND_URL` (configured in `frontend/.env.development`).

To build for production:
```bash
cd frontend
pnpm build
```

### 4. Subject Catalogue & Curriculum
For programme/regulation configuration (`config/programmes.json`, `config/regulations.json`) and importing CBIT subject catalogues, see [docs/catalogue_curriculum_guide.md](docs/catalogue_curriculum_guide.md).

---

## Contributing

Contributions are welcome! Please read [.github/CONTRIBUTING.md](.github/CONTRIBUTING.md) and our [.github/CODE_OF_CONDUCT.md](.github/CODE_OF_CONDUCT.md) before opening a pull request.

---

## License & Acknowledgments

Distributed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE) for full terms.

Adapted from the open-source [IQPS project by metakgp](https://github.com/metakgp/iqps-go).
