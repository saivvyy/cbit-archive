import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    isMeaninglessFilename,
    isValidCourseNameCandidate,
    extractDetailsFromText
} from '../src/utils/ocrInference.ts';
import { validateCourseCode, validate } from '../src/utils/validateInput.ts';

test('Detect meaningless filenames: UUIDs, hashes, and generic names', () => {
    const meaningless = [
        // UUIDs
        'fd9829f-2b1e-4400-8585-29fe40e39938.pdf',
        'c4b1d3e8-5b2a-4c9f-8e1d-123456789abc.pdf',
        'FD9829F-2B1E-4400-8585-29FE40E39938.PDF',
        'fd9829f-2b1e-4400-8585-29fe40e39938',
        // Hexadecimal / hash filenames
        '49f67df6a2d6ef16012531c85c94b6d6b532688786d3d7bf9706f9ec678d9f64.pdf',
        'e3b0c44298fc1c149afbf4c8996fb924.pdf',
        'a1b2c3d4e5f60718293a4b5c.pdf',
        // Generic names
        'document.pdf',
        'document (1).pdf',
        'scan.pdf',
        'scan_001.pdf',
        'scanned-document.pdf',
        'file.pdf',
        'file_1.pdf',
        'download.pdf',
        'download (2).pdf',
        'untitled.pdf',
        'output.pdf',
        'test.pdf',
        'paper.pdf',
        'qp.pdf',
        // Camera / timestamp prefixes
        'IMG_20261122_182030.pdf',
        'PXL_20261122_091522.pdf',
        '160121733001.pdf',
        '20261122_153045.pdf',
    ];

    for (const filename of meaningless) {
        assert.equal(
            isMeaninglessFilename(filename),
            true,
            `Expected "${filename}" to be detected as meaningless`
        );
    }
});

test('Meaningful filenames containing course information are recognized', () => {
    const meaningful = [
        '22ITC01N_Digital_Logic_and_Computer_Architecture.pdf',
        '22ITC05N.pdf',
        '22CHC25_Artificial_Intelligence_in_Chemical_Engineering.pdf',
        'Discrete_Mathematics.pdf',
        'Material_Science_in_Chemical_Engineering.pdf',
        'Digital Logic and Computer Architecture 22ITC01N R22.pdf',
    ];

    for (const filename of meaningful) {
        assert.equal(
            isMeaninglessFilename(filename),
            false,
            `Expected "${filename}" to NOT be detected as meaningless`
        );
    }
});

test('Never use meaningless filenames as course titles', () => {
    const filenames = [
        'fd9829f-2b1e-4400-8585-29fe40e39938.pdf',
        'c4b1d3e8-5b2a-4c9f-8e1d-123456789abc.pdf',
        '49f67df6a2d6ef16012531c85c94b6d6b532688786d3d7bf9706f9ec678d9f64.pdf',
        'document.pdf',
        'scan.pdf',
        'file.pdf',
        'download.pdf',
        'untitled.pdf',
    ];

    for (const filename of filenames) {
        const details = extractDetailsFromText(filename, true);
        assert.equal(
            details.course_name,
            null,
            `Course name for meaningless filename "${filename}" must be null, but got "${details.course_name}"`
        );
        assert.equal(
            details.course_code,
            null,
            `Course code for meaningless filename "${filename}" must be null, but got "${details.course_code}"`
        );
    }
});

test('Course Name Validator rejects UUIDs, hashes, Unknown Course, and generic labels', () => {
    // Invalid candidates
    assert.equal(isValidCourseNameCandidate('fd9829f 2b1e 4400 8585 29fe40e39938'), false);
    assert.equal(isValidCourseNameCandidate('fd9829f-2b1e-4400-8585-29fe40e39938'), false);
    assert.equal(isValidCourseNameCandidate('Unknown Course'), false);
    assert.equal(isValidCourseNameCandidate('unknown course'), false);
    assert.equal(isValidCourseNameCandidate('Unknown'), false);
    assert.equal(isValidCourseNameCandidate('document'), false);
    assert.equal(isValidCourseNameCandidate('scan'), false);
    assert.equal(isValidCourseNameCandidate('scan 001'), false);
    assert.equal(isValidCourseNameCandidate('download'), false);
    assert.equal(isValidCourseNameCandidate('untitled'), false);
    assert.equal(isValidCourseNameCandidate('file'), false);
    assert.equal(isValidCourseNameCandidate('160121733001'), false);
    assert.equal(isValidCourseNameCandidate('IMG 20261122 143521'), false);
    assert.equal(isValidCourseNameCandidate(''), false);
    assert.equal(isValidCourseNameCandidate(null), false);
    assert.equal(isValidCourseNameCandidate(undefined), false);

    // Valid candidates
    assert.equal(isValidCourseNameCandidate('Discrete Mathematics'), true);
    assert.equal(isValidCourseNameCandidate('Material Science in Chemical Engineering'), true);
    assert.equal(isValidCourseNameCandidate('Digital Logic and Computer Architecture'), true);
    assert.equal(isValidCourseNameCandidate('Environmental Science'), true);
    assert.equal(isValidCourseNameCandidate('Artificial Intelligence and Machine Learning'), true);
});

test('Course Code validation rejects "Unknown Course", "Unknown", and "No Code"', () => {
    assert.equal(validateCourseCode('Unknown Course'), false);
    assert.equal(validateCourseCode('unknown course'), false);
    assert.equal(validateCourseCode('Unknown'), false);
    assert.equal(validateCourseCode('No Code'), false);
    assert.equal(validateCourseCode('NEW'), false);
    assert.equal(validateCourseCode(''), false);

    // Valid CBIT course codes
    assert.equal(validateCourseCode('22ITC01N'), true);
    assert.equal(validateCourseCode('20CSC01'), true);
    assert.equal(validateCourseCode('22CHC25'), true);
});

test('Validation accurately flags unpopulated / unextracted papers', () => {
    const unpopulatedPaper = {
        file: { name: 'fd9829f-2b1e-4400-8585-29fe40e39938.pdf', size: 1024 } as any,
        course_code: '',
        course_name: '',
        year: 0,
        exam: '' as any,
        semester: '' as any,
        regulation: '',
        branch: '',
        academic_year: '',
        note: '',
        session: '',
        exam_set: '',
        variant: '',
    };

    const errors = validate(unpopulatedPaper);
    assert.ok(errors.courseCodeErr !== null, 'Course code error must be present');
    assert.ok(errors.courseNameErr !== null, 'Course name error must be present');
    assert.ok(errors.yearErr !== null, 'Year error must be present');
    assert.ok(errors.examErr !== null, 'Exam error must be present');
    assert.ok(errors.semesterErr !== null, 'Semester error must be present');
    assert.ok(errors.regulationErr !== null, 'Regulation error must be present');
});
