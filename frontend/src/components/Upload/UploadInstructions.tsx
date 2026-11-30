import './styles/upload_instructions.scss';

export function UploadInstructions() {
  return (
    <aside className="upload-guidelines-panel">
      <h3 className="guidelines-title">Archival Guidelines</h3>

      <div className="guidelines-list">
        <div className="guideline-item">
          <span className="guideline-step">01</span>
          <div className="guideline-body">
            <span className="item-label">Document Quality</span>
            <p className="item-text">
              Upload clear, readable, complete question papers. Ensure pages are upright and no content is cut off.
            </p>
          </div>
        </div>

        <div className="guideline-item">
          <span className="guideline-step">02</span>
          <div className="guideline-body">
            <span className="item-label">Automated Metadata Extraction</span>
            <p className="item-text">
              Document metadata is automatically extracted during upload. Ensure the paper&apos;s header and examination details are legible for accurate identification.
            </p>
          </div>
        </div>

        <div className="guideline-item">
          <span className="guideline-step">03</span>
          <div className="guideline-body">
            <span className="item-label">Review Metadata</span>
            <p className="item-text">
              Review the extracted course details, regulation, semester, examination type, and year. Correct any inaccurate or missing information before submission.
            </p>
          </div>
        </div>

        <div className="guideline-item">
          <span className="guideline-step">04</span>
          <div className="guideline-body">
            <span className="item-label">Archive Integrity</span>
            <p className="item-text">
              Submit genuine question papers with accurate details. Avoid duplicate uploads and ensure the document corresponds to the selected course.
            </p>
          </div>
        </div>
      </div>
    </aside>
  );
}
