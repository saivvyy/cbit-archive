import assert from 'node:assert/strict';
import { test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { PDFDocument } from 'pdf-lib';
import * as pdfjs from 'pdfjs-dist/legacy/build/pdf.mjs';
import { watermarkPdf, generatePaperFilename, getArchiveWebsiteUrl } from '../src/utils/watermarkPdf.ts';

test('Watermark PDF adds attribution to every page of multi-page document', async () => {
    const testPdfPath = path.resolve('tests/R22A_DM_Class_Test_2_with_Solutions.pdf');
    const originalBytes = fs.readFileSync(testPdfPath);

    const originalDoc = await PDFDocument.load(originalBytes);
    const origPageCount = originalDoc.getPageCount();
    assert.equal(origPageCount, 7, 'Test PDF has 7 pages');

    const watermarkedBytes = await watermarkPdf(originalBytes);
    assert.ok(watermarkedBytes.length > 0, 'Watermarked bytes produced');

    // Parse with pdf-lib to inspect metadata and pages
    const watermarkedDoc = await PDFDocument.load(watermarkedBytes);
    assert.equal(watermarkedDoc.getPageCount(), origPageCount, 'Page count preserved, no extra pages added');
    assert.equal(watermarkedDoc.getSubject(), 'CBIT Question Paper Archive Watermarked', 'Subject metadata set');
    assert.ok(watermarkedDoc.getKeywords()?.includes('cbit-archive-watermarked'), 'Keyword metadata set');

    // Parse with pdfjs-dist to verify validity and extract text
    const loadingTask = pdfjs.getDocument({ data: watermarkedBytes });
    const renderedDoc = await loadingTask.promise;
    assert.equal(renderedDoc.numPages, 7, 'Rendered doc has 7 pages');

    for (let i = 1; i <= renderedDoc.numPages; i++) {
        const page = await renderedDoc.getPage(i);
        const textContent = await page.getTextContent();
        const pageText = textContent.items.map((it: any) => it.str).join(' ');
        assert.ok(
            pageText.includes('Downloaded from CBIT Archive'),
            `Page ${i} must contain "Downloaded from CBIT Archive"`
        );
    }
});

test('Idempotency: Re-watermarking does not duplicate attribution', async () => {
    const testPdfPath = path.resolve('tests/R22A_DM_Class_Test_2_with_Solutions.pdf');
    const originalBytes = fs.readFileSync(testPdfPath);

    const firstRunBytes = await watermarkPdf(originalBytes);
    const secondRunBytes = await watermarkPdf(firstRunBytes);

    // Second run should return identical bytes or unchanged page structure
    const doc1 = await PDFDocument.load(firstRunBytes);
    const doc2 = await PDFDocument.load(secondRunBytes);
    assert.equal(doc1.getPageCount(), doc2.getPageCount(), 'Page count remains equal');
    assert.equal(firstRunBytes.length, secondRunBytes.length, 'Bytes should be identical due to idempotency');
});

test('Clean descriptive filename generation', () => {
    const name1 = generatePaperFilename({
        course_code: '22ITC05N',
        regulation: 'R22A',
        exam: 'mid2',
        year: 2026,
    });
    assert.equal(name1, '22ITC05N_R22A_MID2_2026.pdf');

    const name2 = generatePaperFilename({
        course_code: '20CSC01',
        regulation: 'R20',
        exam: 'see',
        year: 2024,
    });
    assert.equal(name2, '20CSC01_R20_SEE_2024.pdf');
});
