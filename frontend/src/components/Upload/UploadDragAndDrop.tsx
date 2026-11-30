import { useState } from "react";
import { FaCloudArrowUp, FaFolderOpen } from "react-icons/fa6";
import './styles/upload_drag_and_drop.scss';

interface IUploadDragAndDropProps {
  max_upload_limit: number;
  addQPapers: (newFiles: File[]) => void;
  openFileDialog: React.MouseEventHandler;
}

export function UploadDragAndDrop(props: IUploadDragAndDropProps) {
  const [isDragging, setIsDragging] = useState<boolean>(false);

  const onDragEnter: React.DragEventHandler<HTMLDivElement> = (e) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDragging(true);
  };

  const onDragExit: React.DragEventHandler<HTMLDivElement> = (e) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDragging(false);
  };

  const onFileDrop: React.DragEventHandler<HTMLDivElement> = (e) => {
    e.preventDefault();
    e.stopPropagation();
    setIsDragging(false);

    if (e.dataTransfer && e.dataTransfer.files) {
      const files = Array.from(e.dataTransfer.files);
      if (files.length > 0) {
        props.addQPapers(files);
      }
      e.dataTransfer.clearData();
    }
  };

  return (
    <div
      className={`upload-dropzone-box ${isDragging ? "active" : ""}`}
      onDragOver={onDragEnter}
      onDragLeave={onDragExit}
      onDrop={onFileDrop}
      onClick={props.openFileDialog}
      role="button"
      tabIndex={0}
      aria-label="Upload question paper files"
    >
      <div className="dropzone-inner">
        <div className="dropzone-icon-ring">
          <FaCloudArrowUp className="dropzone-icon" aria-hidden="true" />
        </div>
        <div className="dropzone-copy">
          <span className="dropzone-headline">
            Deposit question paper PDFs
          </span>
          <span className="dropzone-sub">
            Drag files onto this canvas, or <span className="browse-action"><FaFolderOpen aria-hidden="true" /> browse from device</span>
          </span>
          <span className="dropzone-spec">
            PDF files only • Up to {props.max_upload_limit} papers per batch • Max 10 MB each
          </span>
        </div>
      </div>
    </div>
  );
}
