import { PDFDocument, rgb, StandardFonts, PDFName, PDFString, PDFArray, degrees } from 'pdf-lib';
import { LOGO_SYMBOL_PNG_BASE64 } from './logoSymbolBase64.ts';

const WATERMARK_SUBJECT = 'CBIT Question Paper Archive Watermarked';
const WATERMARK_KEYWORD = 'cbit-archive-watermarked';

/**
 * Returns the configured canonical archive website URL.
 * Never uses localhost in production.
 */
export function getArchiveWebsiteUrl(): string {
  const envUrl = (import.meta as any).env?.VITE_SITE_URL || (import.meta as any).env?.VITE_APP_URL;
  if (envUrl) return envUrl;

  if (typeof window !== 'undefined') {
    const origin = window.location.origin;
    if (!origin.includes('localhost') && !origin.includes('127.0.0.1')) {
      return origin;
    }
  }
  return 'https://archive.cbit.org.in';
}

/**
 * Helper to decode base64 string to Uint8Array safely across Browser and Node environments.
 */
function base64ToUint8Array(base64: string): Uint8Array {
  if (typeof atob === 'function') {
    const binaryString = atob(base64);
    const len = binaryString.length;
    const bytes = new Uint8Array(len);
    for (let i = 0; i < len; i++) {
      bytes[i] = binaryString.charCodeAt(i);
    }
    return bytes;
  }
  // Node.js fallback
  const nodeBuffer = (globalThis as any).Buffer;
  if (nodeBuffer) {
    return new Uint8Array(nodeBuffer.from(base64, 'base64'));
  }
  throw new Error('No base64 decoder available in current environment');
}

/**
 * Loads a PDF ArrayBuffer or Uint8Array, adds the branded attribution footer
 * to every page, and returns the watermarked Uint8Array.
 * If the PDF already carries the archive watermark, returns the original bytes untouched.
 */
export async function watermarkPdf(pdfBytes: ArrayBuffer | Uint8Array): Promise<Uint8Array> {
  const pdfDoc = await PDFDocument.load(pdfBytes, { ignoreEncryption: true });

  // 1. Idempotency safeguard: Do not re-watermark if already watermarked
  const existingSubject = pdfDoc.getSubject();
  const existingKeywords = pdfDoc.getKeywords();
  if (existingSubject === WATERMARK_SUBJECT || existingKeywords?.includes(WATERMARK_KEYWORD)) {
    return pdfBytes instanceof Uint8Array ? pdfBytes : new Uint8Array(pdfBytes);
  }

  // 2. Load standard fonts
  const fontRegular = await pdfDoc.embedFont(StandardFonts.Helvetica);
  const fontBold = await pdfDoc.embedFont(StandardFonts.HelveticaBold);

  // 3. Load emblem PNG directly from base64 (synchronous, 100% reliable, zero network dependency)
  let logoImage: any = null;
  try {
    const logoBytes = base64ToUint8Array(LOGO_SYMBOL_PNG_BASE64);
    logoImage = await pdfDoc.embedPng(logoBytes);
  } catch (err) {
    console.warn('Failed to embed logo PNG into PDF:', err);
  }

  const websiteUrl = getArchiveWebsiteUrl();
  const displayUrl = websiteUrl.replace(/^https?:\/\//, '');

  const textLabel = 'Downloaded from CBIT Archive';
  const textSep = ' • ';
  const fontSize = 6.5;
  const logoSize = 8;
  const gap = 3.5;
  const footerY = 6.5; // Calibrated to sit comfortably within bottom margin without covering content

  const pages = pdfDoc.getPages();

  for (const page of pages) {
    const { width, height } = page.getSize();
    const rotation = page.getRotation().angle;

    const labelW = fontBold.widthOfTextAtSize(textLabel, fontSize);
    const sepW = fontRegular.widthOfTextAtSize(textSep, fontSize);
    const urlW = fontRegular.widthOfTextAtSize(displayUrl, fontSize);

    const contentW = (logoImage ? logoSize + gap : 0) + labelW + sepW + urlW;

    // Standard portrait orientation (0° or 360°)
    if (rotation === 0 || rotation === 360) {
      const startX = Math.max(8, (width - contentW) / 2);
      let curX = startX;

      // Draw logo
      if (logoImage) {
        page.drawImage(logoImage, {
          x: curX,
          y: footerY - 1,
          width: logoSize,
          height: logoSize,
          opacity: 0.9,
        });
        curX += logoSize + gap;
      }

      // Draw "Downloaded from CBIT Archive"
      page.drawText(textLabel, {
        x: curX,
        y: footerY,
        size: fontSize,
        font: fontBold,
        color: rgb(0.12, 0.29, 0.22), // Forest #1F4A38
        opacity: 0.92,
      });
      curX += labelW;

      // Draw bullet
      page.drawText(textSep, {
        x: curX,
        y: footerY,
        size: fontSize,
        font: fontRegular,
        color: rgb(0.45, 0.45, 0.45),
        opacity: 0.75,
      });
      curX += sepW;

      // Draw clickable website URL
      const linkX = curX;
      page.drawText(displayUrl, {
        x: linkX,
        y: footerY,
        size: fontSize,
        font: fontRegular,
        color: rgb(0.12, 0.29, 0.22),
        opacity: 0.92,
      });

      // Add PDF clickable Link Annotation over the attribution footer
      try {
        const linkAnnot = pdfDoc.context.register(
          pdfDoc.context.obj({
            Type: 'Annot',
            Subtype: 'Link',
            Rect: [startX, footerY - 2, startX + contentW, footerY + fontSize + 2],
            Border: [0, 0, 0],
            A: {
              Type: 'Action',
              S: 'URI',
              URI: PDFString.of(websiteUrl),
            },
          })
        );

        let annots = page.node.get(PDFName.of('Annots'));
        if (!annots) {
          page.node.set(PDFName.of('Annots'), pdfDoc.context.obj([linkAnnot]));
        } else if (annots instanceof PDFArray) {
          annots.push(linkAnnot);
        }
      } catch (annotErr) {
        // Annotation failure should not prevent PDF save
      }
    } else if (rotation === 90) {
      // In 90° rotated page, bottom is at x = width - footerY
      const startY = Math.max(8, (height - contentW) / 2);
      if (logoImage) {
        page.drawImage(logoImage, {
          x: width - footerY - logoSize,
          y: startY,
          width: logoSize,
          height: logoSize,
          rotate: degrees(90),
        });
      }
      page.drawText(`${textLabel}${textSep}${displayUrl}`, {
        x: width - footerY,
        y: startY + (logoImage ? logoSize + gap : 0),
        size: fontSize,
        font: fontRegular,
        color: rgb(0.12, 0.29, 0.22),
        rotate: degrees(90),
      });
    }
  }

  // 4. Set document metadata
  pdfDoc.setSubject(WATERMARK_SUBJECT);
  pdfDoc.setKeywords([WATERMARK_KEYWORD]);
  pdfDoc.setCreator(`CBIT Archive (${displayUrl})`);

  return await pdfDoc.save();
}

/**
 * Generates a clean download filename for a question paper.
 */
export function generatePaperFilename(paper: {
  course_code?: string | null;
  course_name?: string | null;
  exam?: string | null;
  year?: number | null;
  regulation?: string | null;
}): string {
  const parts: string[] = [];
  if (paper.course_code) parts.push(paper.course_code);
  if (paper.regulation) parts.push(paper.regulation);
  if (paper.exam) parts.push(paper.exam.toUpperCase());
  if (paper.year) parts.push(paper.year.toString());
  const base = parts.length > 0 ? parts.join('_') : 'Question_Paper';
  return `${base}.pdf`;
}

/**
 * Downloads a question paper with the archive watermark applied.
 */
export async function downloadWatermarkedPaper(
  filelink: string,
  filename: string,
  onProgress?: (status: 'downloading' | 'watermarking' | 'complete' | 'error') => void
): Promise<void> {
  try {
    onProgress?.('downloading');
    const resp = await fetch(filelink);
    if (!resp.ok) {
      throw new Error(`Failed to fetch PDF (${resp.status} ${resp.statusText})`);
    }

    const originalBytes = await resp.arrayBuffer();

    onProgress?.('watermarking');
    const watermarkedBytes = await watermarkPdf(originalBytes);

    // Trigger browser download via Blob URL
    const blob = new Blob([watermarkedBytes], { type: 'application/pdf' });
    const blobUrl = URL.createObjectURL(blob);

    const a = document.createElement('a');
    a.href = blobUrl;
    a.download = filename.endsWith('.pdf') ? filename : `${filename}.pdf`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);

    setTimeout(() => {
      URL.revokeObjectURL(blobUrl);
    }, 15000);

    onProgress?.('complete');
  } catch (err) {
    onProgress?.('error');
    throw err;
  }
}

/**
 * Opens a question paper in a new tab with the archive watermark applied.
 * Opens the new tab synchronously on click to preserve user gesture activation.
 */
export async function openWatermarkedPaper(
  filelink: string,
  onProgress?: (status: 'downloading' | 'watermarking' | 'complete' | 'error') => void
): Promise<void> {
  // 1. Open blank window synchronously to prevent browser popup blockers
  const targetWindow = window.open('about:blank', '_blank');

  try {
    onProgress?.('downloading');
    const resp = await fetch(filelink);
    if (!resp.ok) {
      if (targetWindow) {
        targetWindow.location.href = filelink;
      } else {
        window.open(filelink, '_blank', 'noopener,noreferrer');
      }
      return;
    }

    const originalBytes = await resp.arrayBuffer();
    onProgress?.('watermarking');
    const watermarkedBytes = await watermarkPdf(originalBytes);

    const blob = new Blob([watermarkedBytes], { type: 'application/pdf' });
    const blobUrl = URL.createObjectURL(blob);

    if (targetWindow) {
      targetWindow.location.href = blobUrl;
    } else {
      window.open(blobUrl, '_blank', 'noopener,noreferrer');
    }
    onProgress?.('complete');

    setTimeout(() => {
      URL.revokeObjectURL(blobUrl);
    }, 60000);
  } catch (err) {
    if (targetWindow) {
      targetWindow.location.href = filelink;
    } else {
      window.open(filelink, '_blank', 'noopener,noreferrer');
    }
  }
}
