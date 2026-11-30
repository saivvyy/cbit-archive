import assert from "node:assert/strict";
import { test } from "node:test";
import { processNewUploadFiles } from "../src/utils/uploadQueue.ts";

function createMockFile(name: string, size: number = 1024, type: string = "application/pdf"): File {
  return {
    name,
    size,
    type,
    slice: () => new Blob(),
    lastModified: Date.now(),
    arrayBuffer: async () => new ArrayBuffer(size),
    text: async () => "",
    stream: () => new ReadableStream()
  } as unknown as File;
}

test("Test Case 1: Select 10 files into empty queue -> 10 accepted, 0 rejected", () => {
  const incoming = Array.from({ length: 10 }, (_, i) => createMockFile(`paper_${i + 1}.pdf`));
  const res = processNewUploadFiles(incoming, [], 10);

  assert.equal(res.acceptedFiles.length, 10);
  assert.equal(res.rejectedDueToLimitCount, 0);
  assert.equal(res.feedbackMessage, null);
});

test("Test Case 2: Select 12 files simultaneously into empty queue -> 10 accepted, 2 rejected with feedback", () => {
  const incoming = Array.from({ length: 12 }, (_, i) => createMockFile(`paper_${i + 1}.pdf`));
  const res = processNewUploadFiles(incoming, [], 10);

  assert.equal(res.acceptedFiles.length, 10);
  assert.equal(res.rejectedDueToLimitCount, 2);
  assert.equal(
    res.feedbackMessage,
    "You can upload a maximum of 10 papers per batch. 10 files were added; 2 were not added because the limit was reached."
  );
});

test("Test Case 3: Queue already contains 8 files, add 5 more -> 2 accepted, 3 rejected with feedback", () => {
  const existingFilenames = Array.from({ length: 8 }, (_, i) => `existing_${i + 1}.pdf`);
  const incoming = Array.from({ length: 5 }, (_, i) => createMockFile(`new_paper_${i + 1}.pdf`));

  const res = processNewUploadFiles(incoming, existingFilenames, 10);

  assert.equal(res.acceptedFiles.length, 2);
  assert.equal(res.rejectedDueToLimitCount, 3);
  assert.equal(
    res.feedbackMessage,
    "You can upload a maximum of 10 papers per batch. 2 files were added; 3 were not added because the limit was reached."
  );
});

test("Test Case 4 & 5: Drag-and-drop applies exact same limit enforcement", () => {
  // Case 4: Drag 12 into empty
  const drag12 = Array.from({ length: 12 }, (_, i) => createMockFile(`drag_${i + 1}.pdf`));
  const res4 = processNewUploadFiles(drag12, [], 10);
  assert.equal(res4.acceptedFiles.length, 10);
  assert.equal(res4.rejectedDueToLimitCount, 2);

  // Case 5: Drag into queue already containing 8
  const existing8 = Array.from({ length: 8 }, (_, i) => `queued_${i + 1}.pdf`);
  const drag5 = Array.from({ length: 5 }, (_, i) => createMockFile(`extra_${i + 1}.pdf`));
  const res5 = processNewUploadFiles(drag5, existing8, 10);
  assert.equal(res5.acceptedFiles.length, 2);
  assert.equal(res5.rejectedDueToLimitCount, 3);
});

test("Test Case 6: Removing 1 file from full queue (10) allows adding 1 file", () => {
  const fullQueue = Array.from({ length: 10 }, (_, i) => `paper_${i + 1}.pdf`);
  // Remove paper_10.pdf -> queue has 9 items
  const queueAfterRemoval = fullQueue.filter((name) => name !== "paper_10.pdf");
  assert.equal(queueAfterRemoval.length, 9);

  const newSelection = [createMockFile("replacement.pdf")];
  const res = processNewUploadFiles(newSelection, queueAfterRemoval, 10);

  assert.equal(res.acceptedFiles.length, 1);
  assert.equal(res.rejectedDueToLimitCount, 0);
  assert.equal(res.feedbackMessage, null);
  assert.equal(queueAfterRemoval.length + res.acceptedFiles.length, 10);
});

test("Test Case 7: Upload queue never exceeds 10 under any selection sequence", () => {
  let queue: string[] = [];

  // Sequence 1: add 7
  let res = processNewUploadFiles(
    Array.from({ length: 7 }, (_, i) => createMockFile(`batch1_${i}.pdf`)),
    queue,
    10
  );
  queue = [...queue, ...res.acceptedFiles.map((f) => f.name)];
  assert.ok(queue.length <= 10, "Queue length must not exceed 10");
  assert.equal(queue.length, 7);

  // Sequence 2: add 6 (only 3 fit)
  res = processNewUploadFiles(
    Array.from({ length: 6 }, (_, i) => createMockFile(`batch2_${i}.pdf`)),
    queue,
    10
  );
  queue = [...queue, ...res.acceptedFiles.map((f) => f.name)];
  assert.ok(queue.length <= 10, "Queue length must not exceed 10");
  assert.equal(queue.length, 10);

  // Sequence 3: attempt adding 5 to full queue (0 fit)
  res = processNewUploadFiles(
    Array.from({ length: 5 }, (_, i) => createMockFile(`batch3_${i}.pdf`)),
    queue,
    10
  );
  queue = [...queue, ...res.acceptedFiles.map((f) => f.name)];
  assert.equal(queue.length, 10);
  assert.equal(res.acceptedFiles.length, 0);
  assert.equal(res.rejectedDueToLimitCount, 5);
  assert.equal(
    res.feedbackMessage,
    "You can upload a maximum of 10 papers per batch. The upload queue is already full."
  );
});

test("Test Case 8: Validation safety - non-PDF, oversized, and duplicate detection", () => {
  // Non-PDF rejection
  const nonPdf = [createMockFile("image.png", 500, "image/png")];
  const resNonPdf = processNewUploadFiles(nonPdf, [], 10);
  assert.equal(resNonPdf.acceptedFiles.length, 0);
  assert.equal(resNonPdf.feedbackMessage, "Please select valid PDF files (up to 10 MB each).");

  // Oversized rejection (> 10MB)
  const oversized = [createMockFile("huge.pdf", 11 * 1024 * 1024, "application/pdf")];
  const resOversized = processNewUploadFiles(oversized, [], 10);
  assert.equal(resOversized.acceptedFiles.length, 0);
  assert.equal(resOversized.feedbackMessage, "File exceeds the 10 MB size limit.");

  // Duplicate rejection
  const dup = [createMockFile("existing.pdf", 1024, "application/pdf")];
  const resDup = processNewUploadFiles(dup, ["existing.pdf"], 10);
  assert.equal(resDup.acceptedFiles.length, 0);
  assert.equal(resDup.feedbackMessage, "This file is already in the upload queue.");
});
