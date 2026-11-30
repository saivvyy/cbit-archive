import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  notifyArchiveStatsUpdated,
  subscribeArchiveStats,
  ARCHIVE_STATS_UPDATED_EVENT
} from '../src/utils/statsSync.ts';

// Model representing question paper metadata in archive
interface TestQP {
  id: number;
  course_code: string;
  regulation: string;
  approve_status: boolean;
  is_deleted: boolean;
}

// Pure function computing the authoritative archive statistics matching backend SQL
function computeArchiveStats(papers: TestQP[]) {
  const published = papers.filter((p) => p.approve_status && !p.is_deleted && p.course_code.trim() !== '');
  const total_papers = published.length;

  const distinctCourses = new Set<string>();
  for (const p of published) {
    const key = `${p.course_code.trim().toUpperCase()}::${(p.regulation || '').trim().toUpperCase()}`;
    distinctCourses.add(key);
  }
  const total_courses = distinctCourses.size;

  return { total_papers, total_courses };
}

test('StatsSync: notifyArchiveStatsUpdated invokes active subscribers', () => {
  let callCount = 0;
  const unsubscribe = subscribeArchiveStats(() => {
    callCount += 1;
  });

  notifyArchiveStatsUpdated();
  assert.equal(callCount, 1, 'Subscriber should be called on notifyArchiveStatsUpdated');

  notifyArchiveStatsUpdated();
  assert.equal(callCount, 2, 'Subscriber should be called again on second notify');

  unsubscribe();
  notifyArchiveStatsUpdated();
  assert.equal(callCount, 2, 'Subscriber should not be called after unsubscribe');
});

test('StatsSync: multiple subscribers receive notifications independently', () => {
  let countA = 0;
  let countB = 0;

  const unsubA = subscribeArchiveStats(() => {
    countA += 1;
  });
  const unsubB = subscribeArchiveStats(() => {
    countB += 1;
  });

  notifyArchiveStatsUpdated();
  assert.equal(countA, 1);
  assert.equal(countB, 1);

  unsubA();
  notifyArchiveStatsUpdated();
  assert.equal(countA, 1, 'unsubA should no longer receive notifications');
  assert.equal(countB, 2, 'unsubB should still receive notifications');

  unsubB();
});

test('Scenario 1: Delete a paper when its course has only one published paper -> paper count -1, course count -1', () => {
  const papers: TestQP[] = [
    { id: 1, course_code: '22CEM01', regulation: 'R22', approve_status: true, is_deleted: false },
    { id: 2, course_code: '22BTC31', regulation: 'R22', approve_status: true, is_deleted: false },
    { id: 3, course_code: '22ITC05N', regulation: 'R22A', approve_status: true, is_deleted: false },
  ];

  const before = computeArchiveStats(papers);
  assert.deepEqual(before, { total_papers: 3, total_courses: 3 });

  // Soft-delete paper 1 (22CEM01 - the only paper for this course)
  papers[0].approve_status = false;
  papers[0].is_deleted = true;

  const after = computeArchiveStats(papers);
  assert.deepEqual(after, { total_papers: 2, total_courses: 2 }, 'Both paper count and course count must decrease by 1');
});

test('Scenario 2: Delete a paper when its course has multiple published papers -> paper count -1, course count unchanged', () => {
  const papers: TestQP[] = [
    { id: 1, course_code: '22BTC31', regulation: 'R22', approve_status: true, is_deleted: false },
    { id: 2, course_code: '22BTC31', regulation: 'R22', approve_status: true, is_deleted: false }, // second paper for 22BTC31
    { id: 3, course_code: '22ITC05N', regulation: 'R22A', approve_status: true, is_deleted: false },
  ];

  const before = computeArchiveStats(papers);
  assert.deepEqual(before, { total_papers: 3, total_courses: 2 });

  // Delete paper 1 (one of two papers for 22BTC31)
  papers[0].approve_status = false;
  papers[0].is_deleted = true;

  const after = computeArchiveStats(papers);
  assert.deepEqual(after, { total_papers: 2, total_courses: 2 }, 'Paper count decreases by 1, course count remains 2');
});

test('Scenario 3: Delete an unapproved paper -> public statistics remain unaffected', () => {
  const papers: TestQP[] = [
    { id: 1, course_code: '22BTC31', regulation: 'R22', approve_status: true, is_deleted: false },
    { id: 2, course_code: 'UNAPPROVED101', regulation: 'R22', approve_status: false, is_deleted: false },
  ];

  const before = computeArchiveStats(papers);
  assert.deepEqual(before, { total_papers: 1, total_courses: 1 });

  // Delete unapproved paper
  papers[1].is_deleted = true;

  const after = computeArchiveStats(papers);
  assert.deepEqual(after, { total_papers: 1, total_courses: 1 }, 'Public stats must remain completely unchanged');
});

test('Scenario 4: Delete and restore paper -> stats accurately reflect resulting archive state', () => {
  const papers: TestQP[] = [
    { id: 1, course_code: '22CAC08', regulation: 'R22', approve_status: true, is_deleted: false },
  ];

  const initial = computeArchiveStats(papers);
  assert.deepEqual(initial, { total_papers: 1, total_courses: 1 });

  // Soft-delete
  papers[0].approve_status = false;
  papers[0].is_deleted = true;
  assert.deepEqual(computeArchiveStats(papers), { total_papers: 0, total_courses: 0 });

  // Restore
  papers[0].approve_status = true;
  papers[0].is_deleted = false;
  assert.deepEqual(computeArchiveStats(papers), { total_papers: 1, total_courses: 1 });
});

test('Regulation distinction: Courses with same code across regulations are counted separately', () => {
  const papers: TestQP[] = [
    { id: 1, course_code: '22CSC01', regulation: 'R22', approve_status: true, is_deleted: false },
    { id: 2, course_code: '22CSC01', regulation: 'R22A', approve_status: true, is_deleted: false },
  ];

  const stats = computeArchiveStats(papers);
  assert.deepEqual(stats, { total_papers: 2, total_courses: 2 }, 'Distinct regulations must not be merged');
});
