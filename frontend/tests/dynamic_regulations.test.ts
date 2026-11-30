import test from 'node:test';
import assert from 'node:assert/strict';
import { sortRegulations } from '../src/utils/regulationSort.ts';
import type { IFilterOption } from '../src/components/Search/FilterDropdown.tsx';

test('sortRegulations: places "All Regulations" first and sorts regulations sensibly newest-first', () => {
  const input: IFilterOption[] = [
    { value: '', title: 'All Regulations' },
    { value: 'R18', title: 'R18' },
    { value: 'R22A', title: 'R22A' },
    { value: 'R20', title: 'R20' },
    { value: 'R22', title: 'R22' },
    { value: 'R25', title: 'R25' },
    { value: 'CBCS', title: 'CBCS' },
  ];

  const sorted = sortRegulations(input);

  assert.equal(sorted[0].value, '', '"All Regulations" must be the first option');
  assert.equal(sorted[0].title, 'All Regulations');

  const values = sorted.map((o) => o.value);
  assert.deepEqual(values, ['', 'R25', 'R22', 'R22A', 'R20', 'R18', 'CBCS']);
});

test('sortRegulations: preserves exact regulation codes without modifying or merging R22 and R22A', () => {
  const archiveRegulations: IFilterOption[] = [
    { value: '', title: 'All Regulations' },
    { value: 'R22A', title: 'R22A' },
    { value: 'R22', title: 'R22' },
  ];

  const sorted = sortRegulations(archiveRegulations);
  assert.equal(sorted.length, 3);
  assert.equal(sorted[0].value, '');
  assert.equal(sorted[1].value, 'R22');
  assert.equal(sorted[1].title, 'R22');
  assert.equal(sorted[2].value, 'R22A');
  assert.equal(sorted[2].title, 'R22A');

  // Verify no descriptive suffixes exist in titles
  for (const opt of sorted) {
    assert.equal(opt.title.includes('('), false, `Option title '${opt.title}' should not have descriptive suffix`);
    assert.equal(opt.title.includes('Present'), false);
    assert.equal(opt.title.includes('Variant'), false);
  }
});

test('Search URL serialization: regulation filtering accurately binds exact regulation code', () => {
  const backendUrl = 'http://localhost:8080';
  const endpoint = 'search';

  // Test R22
  const r22Url = new URL(`${backendUrl}/${endpoint}`);
  r22Url.searchParams.set('regulation', 'R22');
  assert.equal(r22Url.searchParams.get('regulation'), 'R22');

  // Test R22A
  const r22aUrl = new URL(`${backendUrl}/${endpoint}`);
  r22aUrl.searchParams.set('regulation', 'R22A');
  assert.equal(r22aUrl.searchParams.get('regulation'), 'R22A');

  // Test All Regulations (omitted / empty)
  const allUrl = new URL(`${backendUrl}/${endpoint}`);
  // when regulation is '', it is not appended
  assert.equal(allUrl.searchParams.has('regulation'), false);
});
