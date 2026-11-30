import { FormEvent, useEffect, useState, useRef } from "react";
import { FaMagnifyingGlass, FaXmark } from "react-icons/fa6";
import { IoShareOutline } from "react-icons/io5";

import './search_form.scss';
import { Exam, ISearchResult } from "../../types/question_paper";
import { copyLink } from "../../utils/copyLink";
import { makeRequest } from "../../utils/backend";
import SearchResults from "./SearchResults";
import { FilterDropdown, IFilterOption } from "./FilterDropdown";
import toast from "react-hot-toast";

import { sortRegulations } from "../../utils/regulationSort";

const DEFAULT_REGULATION_OPTIONS: IFilterOption[] = [
  { value: '', title: 'All Regulations' },
];

const CBIT_BRANCHES = [
  { value: '', title: 'All Departments' },
  { value: 'CIVIL', title: 'Civil Engineering', code: 'CIVIL' },
  { value: 'MECH', title: 'Mechanical Engineering', code: 'MECH' },
  { value: 'EEE', title: 'Electrical & Electronics Engineering', code: 'EEE' },
  { value: 'ECE', title: 'Electronics & Communications Engineering', code: 'ECE' },
  { value: 'CSE', title: 'Computer Science & Engineering', code: 'CSE' },
  { value: 'CSM', title: 'CSE (Artificial Intelligence & Machine Learning)', code: 'CSM' },
  { value: 'CET', title: 'CSE (IoT & Cyber Security including Blockchain Technology)', code: 'CET' },
  { value: 'IT', title: 'Information Technology', code: 'IT' },
  { value: 'AIDS', title: 'Artificial Intelligence & Data Science', code: 'AIDS' },
  { value: 'CHEM', title: 'Chemical Engineering', code: 'CHEM' },
  { value: 'BIOTECH', title: 'Biotechnology', code: 'BIOTECH' },
];

const SEMESTER_OPTIONS = [
  { value: '', title: 'All Semesters' },
  { value: '1', title: 'Semester 1' },
  { value: '2', title: 'Semester 2' },
  { value: '3', title: 'Semester 3' },
  { value: '4', title: 'Semester 4' },
  { value: '5', title: 'Semester 5' },
  { value: '6', title: 'Semester 6' },
  { value: '7', title: 'Semester 7' },
  { value: '8', title: 'Semester 8' },
  { value: 'odd', title: 'Odd Semesters (1, 3, 5, 7)' },
  { value: 'even', title: 'Even Semesters (2, 4, 6, 8)' },
];

const EXAM_OPTIONS: { label: string; value: Exam }[] = [
  { label: 'Mid 1', value: 'mid1' },
  { label: 'Mid 2', value: 'mid2' },
  { label: 'SEE', value: 'see' },
  { label: 'Supplementary', value: 'supplementary' },
];

function CourseSearchForm() {
  const currentURL = new URL(window.location.toString());

  const [query, setQuery] = useState<string>(
    currentURL.searchParams.get('query') ??
    currentURL.searchParams.get('course') ??
    ''
  );
  const [branch, setBranch] = useState<string>(
    currentURL.searchParams.get('branch') ?? ''
  );
  const [regulation, setRegulation] = useState<string>(
    currentURL.searchParams.get('regulation') ?? ''
  );
  const [semester, setSemester] = useState<string>(
    currentURL.searchParams.get('semester') ?? ''
  );
  const [examFilter, setExamFilter] = useState<Exam[]>(
    (currentURL.searchParams.get('exam') ?? 'mid1,mid2,see,supplementary')
      .split(',')
      .filter(Boolean) as Exam[]
  );

  const [searchResults, setSearchResults] = useState<ISearchResult[]>([]);
  const [success, setSuccess] = useState<boolean>(false);
  const [awaitingResponse, setAwaitingResponse] = useState<boolean>(false);
  const [hasSearched, setHasSearched] = useState<boolean>(false);
  const [msg, setMsg] = useState<string>('Enter a search query or filter by department/semester.');
  const [regulationOptions, setRegulationOptions] = useState<IFilterOption[]>(DEFAULT_REGULATION_OPTIONS);

  const courseInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    async function loadRegulations() {
      try {
        const response = await makeRequest('regulations', 'get', null);
        if (response.status === 'success' && Array.isArray(response.data)) {
          const list: IFilterOption[] = [{ value: '', title: 'All Regulations' }];
          for (const item of response.data) {
            const val = (item.value || '').trim();
            // Display clean regulation code only - no descriptive suffixes
            const code = (item.title || item.value || '').trim();
            if (val && !list.some((o) => o.value.toUpperCase() === val.toUpperCase())) {
              list.push({ value: val, title: code });
            }
          }
          setRegulationOptions(sortRegulations(list));
        }
      } catch {
        // Retain All Regulations option on error
      }
    }
    loadRegulations();
  }, []);

  const effectiveRegulationOptions = (() => {
    if (!regulation) return regulationOptions;
    const exists = regulationOptions.some((opt) => opt.value.toUpperCase() === regulation.toUpperCase());
    if (exists) return regulationOptions;
    return [...regulationOptions, { value: regulation, title: regulation }];
  })();

  const hasActiveFilters = Boolean(
    branch || regulation || semester || examFilter.length < EXAM_OPTIONS.length
  );

  const clearFilters = () => {
    setBranch('');
    setRegulation('');
    setSemester('');
    const allExams = EXAM_OPTIONS.map((e) => e.value);
    setExamFilter(allExams);

    const url = new URL(window.location.toString());
    url.searchParams.delete('branch');
    url.searchParams.delete('regulation');
    url.searchParams.delete('semester');
    url.searchParams.delete('exam');
    window.history.replaceState(window.history.state, '', url);

    if (query.trim() !== '') {
      makeRequest('search', 'get', {
        query: query.trim(),
      }).then((response) => {
        if (response.status === 'success') {
          setSearchResults(response.data);
          setSuccess(response.data.length > 0);
          setMsg(response.data.length === 0 ? 'No question papers matched the query.' : '');
        }
      });
    }
  };

  const clearAll = () => {
    setQuery('');
    setBranch('');
    setRegulation('');
    setSemester('');
    setExamFilter(EXAM_OPTIONS.map((e) => e.value));
    setSearchResults([]);
    setSuccess(false);
    setHasSearched(false);
    setMsg('Enter a search query or filter by department/semester.');
    const url = new URL(window.location.toString());
    url.search = '';
    window.history.replaceState(window.history.state, '', url);
  };

  const fetchResults = async () => {
    if (!awaitingResponse) {
      if (query.trim() === '' && branch === '' && regulation === '' && semester === '') return;

      setAwaitingResponse(true);
      setHasSearched(true);

      const response = await makeRequest('search', 'get', {
        query: query.trim(),
        exam: examFilter.length === EXAM_OPTIONS.length ? undefined : examFilter.join(','),
        branch: branch || undefined,
        regulation: regulation || undefined,
        semester: semester || undefined,
      });

      if (response.status === 'success') {
        const data: ISearchResult[] = response.data;
        setSearchResults(data);

        if (data.length === 0) {
          setSuccess(false);
          setMsg('No question papers matched the query.');
        } else {
          setSuccess(true);
          setMsg('');
        }
        setAwaitingResponse(false);
      } else {
        setSuccess(false);
        setAwaitingResponse(false);
        setMsg('Error fetching data. Please try again.');
        console.error('Error fetching data:', response.message);
      }
    }
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    await fetchResults();

    const url = new URL(window.location.toString());
    if (query.trim()) url.searchParams.set('query', query.trim()); else url.searchParams.delete('query');
    if (examFilter.length > 0 && examFilter.length < EXAM_OPTIONS.length) {
      url.searchParams.set('exam', examFilter.join(','));
    } else {
      url.searchParams.delete('exam');
    }
    if (branch) url.searchParams.set('branch', branch); else url.searchParams.delete('branch');
    if (regulation) url.searchParams.set('regulation', regulation); else url.searchParams.delete('regulation');
    if (semester) url.searchParams.set('semester', semester); else url.searchParams.delete('semester');

    window.history.replaceState(window.history.state, '', url);
  };

  const toggleExam = (val: Exam) => {
    setExamFilter((current) => {
      if (current.includes(val)) {
        if (current.length === 1) {
          toast('Select at least one exam category', { icon: 'ℹ️' });
          return current;
        }
        return current.filter((x) => x !== val);
      } else {
        return [...current, val];
      }
    });
  };

  useEffect(() => {
    if (query !== '' || branch !== '' || regulation !== '' || semester !== '') {
      fetchResults();
    }
  }, []);

  return (
    <div className="search-layout">
      {/* Search Input and Primary Controls */}
      <form onSubmit={handleSubmit} className="search-form-grid">
        <div className="search-input-group">
          <div className="input-with-icon">
            <FaMagnifyingGlass className="input-icon" aria-hidden="true" />
            <input
              ref={courseInputRef}
              id="course"
              type="text"
              className="search-input"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search course name or code (e.g. Operating Systems, 20CSC01)..."
              autoComplete="off"
            />
            {query && (
              <button
                type="button"
                className="input-clear-btn"
                onClick={() => {
                  setQuery('');
                  courseInputRef.current?.focus();
                }}
                aria-label="Clear query"
              >
                <FaXmark />
              </button>
            )}
          </div>
          <button
            type="submit"
            className="search-btn"
            disabled={awaitingResponse}
          >
            {awaitingResponse ? 'Searching...' : 'Search'}
          </button>
        </div>

        {/* Structured Filters: Regulation, Department, Semester */}
        <div className="filters-row">
          <div className="filter-cell">
            <label htmlFor="regulation">Regulation</label>
            <FilterDropdown
              id="regulation"
              value={regulation}
              options={effectiveRegulationOptions}
              onChange={(val) => setRegulation(val)}
              ariaLabel="Filter by regulation"
            />
          </div>

          <div className="filter-cell">
            <label htmlFor="branch">Department</label>
            <FilterDropdown
              id="branch"
              value={branch}
              options={CBIT_BRANCHES}
              onChange={(val) => setBranch(val)}
              ariaLabel="Filter by department"
            />
          </div>

          <div className="filter-cell">
            <label htmlFor="semester">Semester</label>
            <FilterDropdown
              id="semester"
              value={semester}
              options={SEMESTER_OPTIONS}
              onChange={(val) => setSemester(val)}
              ariaLabel="Filter by semester"
              alignMenu="right"
            />
          </div>
        </div>

        {/* Exam Segmented Control & Utility Actions */}
        <div className="controls-bar">
          <div className="exam-segmented-group">
            <span className="control-label">Exam:</span>
            <div className="segmented-control" role="group" aria-label="Filter by exam type">
              {EXAM_OPTIONS.map(({ label, value }) => {
                const isSelected = examFilter.includes(value);
                return (
                  <button
                    key={value}
                    type="button"
                    className={`segment-btn exam-${value} ${isSelected ? 'selected' : ''}`}
                    onClick={() => toggleExam(value)}
                    aria-pressed={isSelected}
                  >
                    {label}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="utility-actions">
            {hasActiveFilters && (
              <button
                type="button"
                className="reset-filters-btn"
                onClick={clearFilters}
              >
                Reset filters
              </button>
            )}

            <button
              type="button"
              className="share-btn"
              onClick={(e) => copyLink(e, window.location.toString())}
              disabled={awaitingResponse || !hasSearched}
              title="Copy share link for this search"
            >
              <IoShareOutline aria-hidden="true" />
              <span>Share</span>
            </button>
          </div>
        </div>
      </form>

      {/* Results Section */}
      <SearchResults
        awaitingResults={awaitingResponse}
        success={success}
        msg={msg}
        results={searchResults}
        hasSearched={hasSearched}
        onClearFilters={clearAll}
      />
    </div>
  );
}

export default CourseSearchForm;
