<div align="center">
  <h1>CBIT Archive</h1>
  <p>
    <i>Past Question Paper Archive &amp; Search Platform for Chaitanya Bharathi Institute of Technology (CBIT)</i>
  </p>
  <p>
    <a href="https://github.com/saivvyy/cbit-archive/issues">Report Bug / Request Feature</a>
  </p>
</div>

---

## About The Project

**CBIT Archive** is a full-stack question paper search, archival, and automated metadata extraction platform built for **Chaitanya Bharathi Institute of Technology (CBIT)**.

### Key Capabilities
- **Search & Filtering**: Search past question papers by course code, course title, department (`CSE`, `CSM`, `CET`, `IT`, `AIDS`, `ECE`, `EEE`, `MECH`, `CIVIL`, `CHEM`, `BIOTECH`), regulation (`R22`, `R22A`, `R20`, etc.), semester, examination type (`Mid 1`, `Mid 2`, `SEE`, `Supplementary`), and year.
- **Vision AI + Browser OCR Metadata Extraction**: Multi-provider zero-cost Vision AI pipeline (Gemini, GLM, Groq) with PDF first-page rendering and browser OCR supplementation.
- **CBIT Branch & Curriculum Normalization**: Canonicalizes CBIT branch variants (e.g., `AI&DS` → `AIDS`, `CSE (IoT, CSBCT)` → `CET`, `CSE (AI&ML)` → `CSM`) and validates against the CBIT subject catalogue.
- **Persistent Cloud Storage & Database**: Rust/Axum backend backed by Supabase PostgreSQL (`sqlx`) and private Supabase Storage (`question-papers` bucket) with SHA-256 deduplication and PDF watermarking.
- **Admin Review Workflow**: GitHub OAuth-authenticated moderation dashboard for reviewing, editing, approving, soft-deleting, and restoring question papers.

---

## Tech Stack

- **Frontend**: React, TypeScript, Vite, SCSS, `pdfjs-dist`, `pdf-lib`, `tesseract.js`
- **Backend**: Rust, Axum, SQLx, PostgreSQL (Supabase), Supabase Storage
- **Configuration**: `config/programmes.json`, `config/regulations.json`, `backend/.env.template`

---

## Local Development

### 1. Backend
```bash
cd backend
cp .env.template .env
# Configure DATABASE_URL, SUPABASE_URL, SUPABASE_SERVICE_ROLE_KEY, and Vision provider keys
cargo test
cargo run
```

### 2. Frontend
```bash
cd frontend
pnpm install
pnpm test
pnpm dev
```

For subject catalogue and curriculum setup, see [docs/catalogue_curriculum_guide.md](docs/catalogue_curriculum_guide.md).

---

## License & Acknowledgments

Distributed under the terms in [LICENSE](LICENSE).

Adapted from an open-source project by **metakgp**.
