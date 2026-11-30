import assert from 'node:assert/strict';
import { test } from 'node:test';
import { formatCourseTitle } from '../src/utils/formatCourseTitle.ts';

test('Consistent Course Title Formatting - Prompt Examples', () => {
  const cases: [string, string][] = [
    ['MATERIAL SCIENCE IN CHEMICAL ENGINEERING', 'Material Science in Chemical Engineering'],
    ['natural language processing', 'Natural Language Processing'],
    ['environmental science', 'Environmental Science'],
    ['artificial intelligence and machine learning', 'Artificial Intelligence and Machine Learning'],
    ['principles OF programming', 'Principles of Programming'],
    ['COMPUTATIONAL FLUID DYNAMICS (CFD)', 'Computational Fluid Dynamics (CFD)'],
    ['internet of things (iot)', 'Internet of Things (IoT)'],
    ['MATHEMATICS - II', 'Mathematics - II'],
    ['AI in Healthcare', 'AI in Healthcare'],
  ];

  for (const [input, expected] of cases) {
    assert.equal(
      formatCourseTitle(input),
      expected,
      `Failed to format "${input}" -> expected "${expected}"`
    );
  }
});

test('Course Title Formatting - Minor words at start, middle, and end', () => {
  // Minor word "The" at beginning -> capitalized
  assert.equal(
    formatCourseTitle('the principles of programming'),
    'The Principles of Programming'
  );
  // Minor word "For" at end -> capitalized
  assert.equal(
    formatCourseTitle('computing for'),
    'Computing For'
  );
  // Multiple minor words in the middle remain lowercase
  assert.equal(
    formatCourseTitle('DESIGN AND ANALYSIS OF ALGORITHMS'),
    'Design and Analysis of Algorithms'
  );
  // Subtitle after colon capitalizes first minor word
  assert.equal(
    formatCourseTitle('SOFTWARE ENGINEERING: AN AGILE APPROACH'),
    'Software Engineering: An Agile Approach'
  );
});

test('Course Title Formatting - Acronyms, Special Cases, and Roman Numerals', () => {
  // Technical acronyms preserved in uppercase
  assert.equal(
    formatCourseTitle('vlsi design and dsp systems'),
    'VLSI Design and DSP Systems'
  );
  assert.equal(
    formatCourseTitle('database management systems (dbms) with sql'),
    'Database Management Systems (DBMS) with SQL'
  );
  assert.equal(
    formatCourseTitle('DIGITAL LOGIC & COMPUTER ARCHITECTURE (DLCA)'),
    'Digital Logic & Computer Architecture (DLCA)'
  );
  assert.equal(
    formatCourseTitle('microprocessors and microcontrollers (ece & eee)'),
    'Microprocessors and Microcontrollers (ECE & EEE)'
  );

  // Special casing like IoT, NoSQL
  assert.equal(
    formatCourseTitle('INTERNET OF THINGS (IOT) AND CLOUD'),
    'Internet of Things (IoT) and Cloud'
  );
  assert.equal(
    formatCourseTitle('nosql databases and big data'),
    'NoSQL Databases and Big Data'
  );

  // Roman numerals
  assert.equal(
    formatCourseTitle('ENGINEERING MATHEMATICS - I'),
    'Engineering Mathematics - I'
  );
  assert.equal(
    formatCourseTitle('ENGINEERING MATHEMATICS - III'),
    'Engineering Mathematics - III'
  );
  assert.equal(
    formatCourseTitle('PHYSICS IV'),
    'Physics IV'
  );

  // Hyphenated compound words
  assert.equal(
    formatCourseTitle('object-oriented programming using c++'),
    'Object-Oriented Programming Using C++'
  );

  // Course codes preserved
  assert.equal(
    formatCourseTitle('22ITC05N DISCRETE MATHEMATICS'),
    '22ITC05N Discrete Mathematics'
  );
});

test('Course Title Formatting - Edge cases (empty, whitespace, non-string)', () => {
  assert.equal(formatCourseTitle(null), '');
  assert.equal(formatCourseTitle(undefined), '');
  assert.equal(formatCourseTitle(''), '');
  assert.equal(formatCourseTitle('   '), '');
  assert.equal(formatCourseTitle('   discrete mathematics   '), 'Discrete Mathematics');
});
