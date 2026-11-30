export interface QueueValidationResult {
  acceptedFiles: File[];
  rejectedDueToLimitCount: number;
  duplicateCount: number;
  nonPdfCount: number;
  oversizedCount: number;
  feedbackMessage: string | null;
  warningMessages: string[];
}

export const MAX_FILE_SIZE_BYTES = 10 * 1024 * 1024; // 10 MB

/**
 * Validates and enforces batch limits, file types, size limits, and duplicates
 * before files are added to the upload queue.
 */
export function processNewUploadFiles(
  incomingFiles: File[],
  currentExistingFilenames: string[],
  maxUploadLimit: number = 10,
  maxFileSizeBytes: number = MAX_FILE_SIZE_BYTES
): QueueValidationResult {
  const warningMessages: string[] = [];

  // 1. Deduplicate incoming files within the incoming selection
  const uniqueIncoming: File[] = [];
  const seenIncomingNames = new Set<string>();
  for (const file of incomingFiles) {
    if (!seenIncomingNames.has(file.name)) {
      seenIncomingNames.add(file.name);
      uniqueIncoming.push(file);
    }
  }

  // 2. Validate PDF format
  const validPdfs: File[] = [];
  let nonPdfCount = 0;
  for (const file of uniqueIncoming) {
    const isPdf = file.type === "application/pdf" || file.name.toLowerCase().endsWith(".pdf");
    if (isPdf) {
      validPdfs.push(file);
    } else {
      nonPdfCount++;
    }
  }

  if (nonPdfCount > 0) {
    if (validPdfs.length === 0) {
      return {
        acceptedFiles: [],
        rejectedDueToLimitCount: 0,
        duplicateCount: 0,
        nonPdfCount,
        oversizedCount: 0,
        feedbackMessage: "Please select valid PDF files (up to 10 MB each).",
        warningMessages: ["Please select valid PDF files (up to 10 MB each)."]
      };
    } else {
      warningMessages.push(
        `${nonPdfCount} non-PDF ${nonPdfCount === 1 ? 'file was' : 'files were'} skipped.`
      );
    }
  }

  // 3. Validate file size (up to 10 MB)
  const validSizedPdfs: File[] = [];
  let oversizedCount = 0;
  for (const file of validPdfs) {
    if (file.size > maxFileSizeBytes) {
      oversizedCount++;
    } else {
      validSizedPdfs.push(file);
    }
  }

  if (oversizedCount > 0) {
    if (validSizedPdfs.length === 0) {
      return {
        acceptedFiles: [],
        rejectedDueToLimitCount: 0,
        duplicateCount: 0,
        nonPdfCount,
        oversizedCount,
        feedbackMessage: `${oversizedCount === 1 ? 'File exceeds' : 'Files exceed'} the 10 MB size limit.`,
        warningMessages: [`${oversizedCount === 1 ? 'File exceeds' : 'Files exceed'} the 10 MB size limit.`]
      };
    } else {
      warningMessages.push(
        `${oversizedCount} ${oversizedCount === 1 ? 'file exceeds' : 'files exceed'} the 10 MB limit and ${oversizedCount === 1 ? 'was' : 'were'} skipped.`
      );
    }
  }

  // 4. Duplicate detection against current queue
  const existingSet = new Set(currentExistingFilenames);
  const nonDuplicateFiles: File[] = [];
  let duplicateCount = 0;
  for (const file of validSizedPdfs) {
    if (existingSet.has(file.name)) {
      duplicateCount++;
    } else {
      nonDuplicateFiles.push(file);
    }
  }

  if (duplicateCount > 0) {
    if (nonDuplicateFiles.length === 0) {
      return {
        acceptedFiles: [],
        rejectedDueToLimitCount: 0,
        duplicateCount,
        nonPdfCount,
        oversizedCount,
        feedbackMessage: duplicateCount === 1
          ? "This file is already in the upload queue."
          : "Selected files are already in the upload queue.",
        warningMessages: ["Selected file(s) are already in the upload queue."]
      };
    } else {
      warningMessages.push(
        `${duplicateCount} duplicate ${duplicateCount === 1 ? 'file was' : 'files were'} skipped.`
      );
    }
  }

  // 5. Strict batch limit enforcement
  const currentCount = currentExistingFilenames.length;
  const remainingSlots = Math.max(0, maxUploadLimit - currentCount);

  if (remainingSlots <= 0) {
    const limitMessage = `You can upload a maximum of ${maxUploadLimit} papers per batch. The upload queue is already full.`;
    return {
      acceptedFiles: [],
      rejectedDueToLimitCount: nonDuplicateFiles.length,
      duplicateCount,
      nonPdfCount,
      oversizedCount,
      feedbackMessage: limitMessage,
      warningMessages: [...warningMessages, limitMessage]
    };
  }

  if (nonDuplicateFiles.length > remainingSlots) {
    const acceptedFiles = nonDuplicateFiles.slice(0, remainingSlots);
    const rejectedDueToLimitCount = nonDuplicateFiles.length - remainingSlots;
    const addedCount = acceptedFiles.length;

    const addedText = addedCount === 1 ? "1 file was added" : `${addedCount} files were added`;
    const rejectedText = rejectedDueToLimitCount === 1
      ? "1 was not added because the limit was reached"
      : `${rejectedDueToLimitCount} were not added because the limit was reached`;

    const limitMessage = `You can upload a maximum of ${maxUploadLimit} papers per batch. ${addedText}; ${rejectedText}.`;

    return {
      acceptedFiles,
      rejectedDueToLimitCount,
      duplicateCount,
      nonPdfCount,
      oversizedCount,
      feedbackMessage: limitMessage,
      warningMessages: [...warningMessages, limitMessage]
    };
  }

  // Fits within remaining slots
  return {
    acceptedFiles: nonDuplicateFiles,
    rejectedDueToLimitCount: 0,
    duplicateCount,
    nonPdfCount,
    oversizedCount,
    feedbackMessage: null,
    warningMessages
  };
}
