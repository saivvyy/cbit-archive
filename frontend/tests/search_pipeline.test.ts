import test from 'node:test';
import assert from 'node:assert/strict';

test('Search URL serialization: undefined, null, and empty string filters are excluded', () => {
  const backendUrl = 'http://localhost:8080';
  const endpoint = 'search';

  const body: Record<string, any> = {
    query: '22CHC25',
    exam: 'mid1,mid2,see,supplementary',
    branch: undefined,
    regulation: undefined,
    semester: undefined,
  };

  const requestURL = new URL(`${backendUrl}/${endpoint}`);
  Object.entries(body).forEach(([key, value]) => {
    if (value !== undefined && value !== null && value !== '') {
      requestURL.searchParams.set(key, String(value));
    }
  });

  const finalUrl = requestURL.toString();
  assert.equal(finalUrl, 'http://localhost:8080/search?query=22CHC25&exam=mid1%2Cmid2%2Csee%2Csupplementary');
  assert.equal(requestURL.searchParams.has('branch'), false, 'branch must not be serialized as "undefined"');
  assert.equal(requestURL.searchParams.has('regulation'), false, 'regulation must not be serialized as "undefined"');
  assert.equal(requestURL.searchParams.has('semester'), false, 'semester must not be serialized as "undefined"');
});

test('Search URL serialization: active non-empty filters are properly preserved', () => {
  const backendUrl = 'http://localhost:8080';
  const endpoint = 'search';

  const body: Record<string, any> = {
    query: '22CHC25',
    exam: 'see',
    branch: 'CHEM',
    regulation: 'R22',
    semester: '7',
  };

  const requestURL = new URL(`${backendUrl}/${endpoint}`);
  Object.entries(body).forEach(([key, value]) => {
    if (value !== undefined && value !== null && value !== '') {
      requestURL.searchParams.set(key, String(value));
    }
  });

  assert.equal(requestURL.searchParams.get('query'), '22CHC25');
  assert.equal(requestURL.searchParams.get('exam'), 'see');
  assert.equal(requestURL.searchParams.get('branch'), 'CHEM');
  assert.equal(requestURL.searchParams.get('regulation'), 'R22');
  assert.equal(requestURL.searchParams.get('semester'), '7');
});

test('Filter reset clears filter params from URL while preserving search query', () => {
  const currentURL = new URL('http://localhost:5173/?query=22CHC25&branch=CHEM&regulation=R22&semester=7&exam=see');

  // Simulating filter reset
  currentURL.searchParams.delete('branch');
  currentURL.searchParams.delete('regulation');
  currentURL.searchParams.delete('semester');
  currentURL.searchParams.delete('exam');

  assert.equal(currentURL.searchParams.get('query'), '22CHC25');
  assert.equal(currentURL.searchParams.has('branch'), false);
  assert.equal(currentURL.searchParams.has('regulation'), false);
  assert.equal(currentURL.searchParams.has('semester'), false);
  assert.equal(currentURL.searchParams.has('exam'), false);
});
