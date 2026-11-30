import { useEffect, useRef, useState, useCallback } from 'react';
import * as pdfjs from 'pdfjs-dist';
import pdfWorker from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import {
  FaMagnifyingGlassPlus,
  FaMagnifyingGlassMinus,
  FaChevronLeft,
  FaChevronRight,
  FaExpand,
  FaCompress,
  FaArrowUpRightFromSquare,
  FaArrowRotateRight,
  FaFilePdf
} from 'react-icons/fa6';
import { openWatermarkedPaper } from '../../utils/watermarkPdf';
import './styles/pdf_viewer.scss';

// Ensure worker is configured
if (!pdfjs.GlobalWorkerOptions.workerSrc) {
  pdfjs.GlobalWorkerOptions.workerSrc = pdfWorker;
}

export interface IPdfViewerProps {
  url?: string;
  file?: File;
  title?: string;
  className?: string;
}

export default function PdfViewer({ url, file, title: _title, className = '' }: IPdfViewerProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const canvasContainerRef = useRef<HTMLDivElement>(null);
  const currentRenderTaskRef = useRef<any>(null);

  const [pdfDoc, setPdfDoc] = useState<pdfjs.PDFDocumentProxy | null>(null);
  const [currentPage, setCurrentPage] = useState<number>(1);
  const [numPages, setNumPages] = useState<number>(0);
  const [scale, setScale] = useState<number>(1.0);
  const [loading, setLoading] = useState<boolean>(true);
  const [renderingPage, setRenderingPage] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const [isFullscreen, setIsFullscreen] = useState<boolean>(false);

  // Generate resolved link for external opening
  const [resolvedUrl, setResolvedUrl] = useState<string>('');

  // 1. Load the PDF document
  const loadDocument = useCallback(async () => {
    setLoading(true);
    setError(null);
    setPdfDoc(null);
    setCurrentPage(1);

    try {
      let docData: ArrayBuffer;

      if (file) {
        docData = await file.arrayBuffer();
        setResolvedUrl(URL.createObjectURL(file));
      } else if (url) {
        setResolvedUrl(url);
        const response = await fetch(url);
        if (!response.ok) {
          throw new Error(`Server returned HTTP ${response.status} ${response.statusText}`);
        }
        docData = await response.arrayBuffer();
      } else {
        throw new Error('No PDF source provided.');
      }

      const loadingTask = pdfjs.getDocument({
        data: docData,
        cMapUrl: 'https://cdn.jsdelivr.net/npm/pdfjs-dist@4.6.82/cmaps/',
        cMapPacked: true,
      });

      const loadedDoc = await loadingTask.promise;
      setPdfDoc(loadedDoc);
      setNumPages(loadedDoc.numPages);
      setLoading(false);
    } catch (err: any) {
      console.error('PDF document load error:', err);
      setError(err?.message || 'Failed to load PDF document.');
      setLoading(false);
    }
  }, [url, file]);

  useEffect(() => {
    loadDocument();

    return () => {
      if (currentRenderTaskRef.current) {
        currentRenderTaskRef.current.cancel();
      }
    };
  }, [loadDocument]);

  // 2. Render current page onto canvas
  const renderCurrentPage = useCallback(async () => {
    if (!pdfDoc || !canvasRef.current) return;

    if (currentRenderTaskRef.current) {
      try {
        currentRenderTaskRef.current.cancel();
        await currentRenderTaskRef.current.promise.catch(() => {});
      } catch {
        // Ignore cancel errors
      }
      currentRenderTaskRef.current = null;
    }

    setRenderingPage(true);

    try {
      const page = await pdfDoc.getPage(currentPage);
      const canvas = canvasRef.current;
      if (!canvas) return;

      const dpr = window.devicePixelRatio || 1;
      const viewport = page.getViewport({ scale });

      canvas.width = Math.floor(viewport.width * dpr);
      canvas.height = Math.floor(viewport.height * dpr);
      canvas.style.width = `${Math.floor(viewport.width)}px`;
      canvas.style.height = `${Math.floor(viewport.height)}px`;

      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      ctx.save();
      ctx.scale(dpr, dpr);

      const renderContext = {
        canvasContext: ctx,
        viewport,
      };

      const renderTask = page.render(renderContext);
      currentRenderTaskRef.current = renderTask;

      await renderTask.promise;
      setRenderingPage(false);
      ctx.restore();
    } catch (err: any) {
      if (err?.name !== 'RenderingCancelledException') {
        console.error('Page render error:', err);
        setRenderingPage(false);
      }
    }
  }, [pdfDoc, currentPage, scale]);

  useEffect(() => {
    if (pdfDoc) {
      renderCurrentPage();
    }
  }, [pdfDoc, currentPage, scale, renderCurrentPage]);

  // 3. Auto fit-to-width on initial load
  const fitToWidth = useCallback(async () => {
    if (!pdfDoc || !containerRef.current) return;
    try {
      const page = await pdfDoc.getPage(currentPage);
      const baseViewport = page.getViewport({ scale: 1 });
      const availableWidth = containerRef.current.clientWidth - 48; // padding
      if (availableWidth > 150) {
        const targetScale = Math.max(0.4, Math.min(2.5, availableWidth / baseViewport.width));
        setScale(parseFloat(targetScale.toFixed(2)));
      }
    } catch (err) {
      console.warn('Fit to width error:', err);
    }
  }, [pdfDoc, currentPage]);

  useEffect(() => {
    if (pdfDoc && !loading) {
      fitToWidth();
    }
  }, [pdfDoc, loading]);

  // Zoom handlers
  const zoomIn = () => setScale((s) => Math.min(3.0, parseFloat((s + 0.2).toFixed(2))));
  const zoomOut = () => setScale((s) => Math.max(0.4, parseFloat((s - 0.2).toFixed(2))));
  const resetZoom = () => setScale(1.0);

  // Page navigation
  const prevPage = () => {
    if (currentPage > 1) setCurrentPage((p) => p - 1);
  };

  const nextPage = () => {
    if (currentPage < numPages) setCurrentPage((p) => p + 1);
  };

  // Reset scroll to top when page changes
  useEffect(() => {
    if (canvasContainerRef.current) {
      canvasContainerRef.current.scrollTop = 0;
    }
  }, [currentPage]);

  // Keyboard navigation
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowLeft') {
      prevPage();
    } else if (e.key === 'ArrowRight') {
      nextPage();
    }
  };

  const toggleFullscreen = () => {
    setIsFullscreen((prev) => !prev);
  };

  return (
    <div
      ref={containerRef}
      className={`pdf-viewer-workspace ${isFullscreen ? 'is-fullscreen' : ''} ${className}`}
      tabIndex={0}
      onKeyDown={handleKeyDown}
      role="region"
      aria-label="PDF Document Viewer"
    >
      {/* Viewer Toolbar */}
      <div className="pdf-toolbar">
        {/* Page Navigation */}
        <div className="toolbar-group page-controls">
          <button
            type="button"
            className="toolbar-btn"
            onClick={prevPage}
            disabled={currentPage <= 1 || loading}
            aria-label="Previous Page"
            title="Previous Page (Left Arrow)"
          >
            <FaChevronLeft aria-hidden="true" />
          </button>
          <span className="page-indicator">
            Page {loading ? '-' : currentPage} of {loading ? '-' : numPages}
          </span>
          <button
            type="button"
            className="toolbar-btn"
            onClick={nextPage}
            disabled={currentPage >= numPages || loading}
            aria-label="Next Page"
            title="Next Page (Right Arrow)"
          >
            <FaChevronRight aria-hidden="true" />
          </button>
        </div>

        {/* Zoom Controls */}
        <div className="toolbar-group zoom-controls">
          <button
            type="button"
            className="toolbar-btn"
            onClick={zoomOut}
            disabled={scale <= 0.4 || loading}
            aria-label="Zoom Out"
            title="Zoom Out"
          >
            <FaMagnifyingGlassMinus aria-hidden="true" />
          </button>
          <button
            type="button"
            className="toolbar-btn scale-btn"
            onClick={resetZoom}
            disabled={loading}
            title="Reset Zoom to 100%"
          >
            {Math.round(scale * 100)}%
          </button>
          <button
            type="button"
            className="toolbar-btn"
            onClick={zoomIn}
            disabled={scale >= 3.0 || loading}
            aria-label="Zoom In"
            title="Zoom In"
          >
            <FaMagnifyingGlassPlus aria-hidden="true" />
          </button>
          <button
            type="button"
            className="toolbar-btn fit-btn"
            onClick={fitToWidth}
            disabled={loading}
            title="Fit to Container Width"
          >
            Fit
          </button>
        </div>

        {/* Fullscreen & Open External */}
        <div className="toolbar-group action-controls">
          <button
            type="button"
            className="toolbar-btn"
            onClick={toggleFullscreen}
            aria-label={isFullscreen ? 'Exit Fullscreen' : 'View Fullscreen'}
            title={isFullscreen ? 'Exit Fullscreen' : 'Expand Fullscreen'}
          >
            {isFullscreen ? <FaCompress aria-hidden="true" /> : <FaExpand aria-hidden="true" />}
          </button>
          {resolvedUrl && (
            <button
              type="button"
              className="toolbar-btn external-link"
              onClick={(e) => {
                e.preventDefault();
                openWatermarkedPaper(resolvedUrl);
              }}
              title="Open Watermarked PDF in New Tab"
              aria-label="Open PDF in new tab"
            >
              <FaArrowUpRightFromSquare aria-hidden="true" />
            </button>
          )}
        </div>
      </div>

      {/* Canvas Viewport */}
      <div ref={canvasContainerRef} className="pdf-canvas-container">
        {loading && (
          <div className="pdf-state-overlay loading">
            <div className="pdf-spinner" role="status" aria-label="Loading PDF" />
            <p className="pdf-state-title">Loading Question Paper</p>
            <p className="pdf-state-desc">Fetching and rendering PDF pages...</p>
          </div>
        )}

        {error && (
          <div className="pdf-state-overlay error">
            <div className="pdf-state-icon">
              <FaFilePdf aria-hidden="true" />
            </div>
            <p className="pdf-state-title">Preview Rendering Failed</p>
            <p className="pdf-state-desc">{error}</p>
            <div className="pdf-state-actions">
              <button type="button" onClick={loadDocument} className="pdf-retry-btn">
                <FaArrowRotateRight aria-hidden="true" />
                <span>Retry Rendering</span>
              </button>
              {resolvedUrl && (
                <a
                  href={resolvedUrl}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="pdf-external-btn"
                >
                  <FaArrowUpRightFromSquare aria-hidden="true" />
                  <span>Open Directly</span>
                </a>
              )}
            </div>
          </div>
        )}

        <div className={`canvas-wrapper ${loading || error ? 'is-hidden' : ''}`}>
          <canvas ref={canvasRef} className="pdf-canvas" />
        </div>
      </div>
    </div>
  );
}
