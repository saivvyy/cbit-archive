import { useEffect, useState } from 'react';
import { ISearchResult } from '../../types/question_paper';
import { copyLink } from '../../utils/copyLink';
import './search_results.scss';
import { IoShareOutline } from 'react-icons/io5';
import { FaFilePdf, FaRegPenToSquare, FaArrowUpRightFromSquare, FaDownload } from 'react-icons/fa6';
import { FilterDropdown } from './FilterDropdown';
import { useAuthContext } from '../../utils/auth';
import { Link } from 'react-router-dom';
import toast from 'react-hot-toast';
import {
  downloadWatermarkedPaper,
  openWatermarkedPaper,
  generatePaperFilename
} from '../../utils/watermarkPdf';
import { formatCourseTitle } from '../../utils/formatCourseTitle';

type SortBy = 'relevance' | 'course_name' | 'year';
type SortOrder = 'ascending' | 'descending';
type FilterByYear = number | null;
type FilterFields = 'filterByYear' | 'sortBy' | 'sortOrder';

interface ISearchResultsProps {
  awaitingResults: boolean;
  success: boolean;
  msg: string;
  results: ISearchResult[];
  hasSearched?: boolean;
  onClearFilters?: () => void;
}

function SearchResults(props: ISearchResultsProps) {
  const [displayedResults, setDisplayedResults] = useState<ISearchResult[]>(props.results);
  const [filterByYear, setFilterByYear] = useState<FilterByYear>(null);
  const [sortBy, setSortBy] = useState<SortBy>('relevance');
  const [sortOrder, setSortOrder] = useState<SortOrder>('descending');
  const [availableYears, setAvailableYears] = useState<number[]>([]);

  const updateFilters = (field: FilterFields, value: string) => {
    switch (field) {
      case 'filterByYear':
        setFilterByYear(value === 'null' ? null : parseInt(value));
        break;
      case 'sortBy':
        setSortBy(value as SortBy);
        break;
      case 'sortOrder':
        setSortOrder(value as SortOrder);
        break;
    }
  };

  const updateDisplayedResults = () => {
    let filtered = props.results.slice();
    if (filterByYear !== null) {
      filtered = filtered.filter((r) => r.year === filterByYear);
    }

    if (sortBy === 'relevance') {
      setDisplayedResults(filtered);
      return;
    }

    const sorted = filtered.sort((a, b) => {
      const fallback_sorting = sortBy === 'year' && filterByYear !== null;
      const effectiveSortBy: SortBy = fallback_sorting ? 'course_name' : sortBy;
      const effectiveOrder: SortOrder = fallback_sorting ? 'ascending' : sortOrder;

      const first = effectiveOrder === 'ascending' ? a : b;
      const second = effectiveOrder === 'ascending' ? b : a;

      switch (effectiveSortBy) {
        case 'year':
          return first.year - second.year;
        case 'course_name':
          return first.course_name.localeCompare(second.course_name);
      }
    });

    setDisplayedResults(sorted);
  };

  useEffect(() => {
    const unique_years = new Set<number>();
    props.results.forEach((r) => unique_years.add(r.year));
    setAvailableYears(Array.from(unique_years.values()).sort().reverse());
    setFilterByYear(null);
    updateDisplayedResults();
  }, [props.results]);

  useEffect(updateDisplayedResults, [filterByYear, sortBy, sortOrder]);

  // Loading indicator
  if (props.awaitingResults) {
    return (
      <div className="results-loading-state">
        <div className="loading-spinner-bar" />
        <span className="loading-label">Searching question papers...</span>
      </div>
    );
  }

  // Pre-search state
  if (!props.hasSearched && props.results.length === 0) {
    return (
      <div className="results-empty-guide">
        <p>Use the search field above or choose your department and semester to find previous papers.</p>
      </div>
    );
  }

  // Empty Results State (Clean, restrained, integrated)
  if (props.results.length === 0 || !props.success) {
    return (
      <div className="results-none">
        <h4 className="none-title">No question papers found</h4>
        <p className="none-desc">
          {props.msg || "No papers matched your search criteria. Try using just the course code (e.g. 20CSC01) or resetting filters."}
        </p>
        <div className="none-actions">
          {props.onClearFilters && (
            <button
              type="button"
              className="btn-text-action"
              onClick={props.onClearFilters}
            >
              Reset all filters
            </button>
          )}
          <span className="separator">|</span>
          <Link to="/upload" className="btn-text-action">
            Upload this question paper
          </Link>
        </div>
      </div>
    );
  }

  return (
    <div className="results-container">
      {/* Results Header Toolbar */}
      <div className="results-header-toolbar">
        <div className="results-count">
          Showing <strong>{displayedResults.length}</strong> {displayedResults.length === 1 ? 'result' : 'results'}
        </div>

        <div className="results-filter-controls">
          <div className="control-cell">
            <FilterDropdown
              id="filter-year"
              value={(filterByYear ?? 'null').toString()}
              options={[
                { value: 'null', title: 'All Years' },
                ...availableYears.map((y) => ({
                  title: y.toString(),
                  value: y.toString(),
                })),
              ]}
              onChange={(val) => updateFilters('filterByYear', val)}
              ariaLabel="Filter by examination year"
              alignMenu="right"
            />
          </div>

          <div className="control-cell">
            <FilterDropdown
              id="filter-sort-by"
              value={sortBy}
              options={[
                { value: 'relevance', title: 'Sort: Relevance' },
                { value: 'year', title: 'Sort: Year' },
                { value: 'course_name', title: 'Sort: Name' },
              ]}
              onChange={(val) => updateFilters('sortBy', val)}
              ariaLabel="Sort papers by"
              alignMenu="right"
            />
          </div>

          <div className="control-cell">
            <FilterDropdown
              id="filter-sort-order"
              value={sortOrder}
              options={[
                { value: 'descending', title: 'Newest First' },
                { value: 'ascending', title: 'Oldest First' },
              ]}
              onChange={(val) => updateFilters('sortOrder', val)}
              ariaLabel="Sort order"
              alignMenu="right"
            />
          </div>
        </div>
      </div>

      {/* Results List */}
      <div className="results-list">
        {displayedResults.map((result) => (
          <ResultRow key={result.id} result={result} />
        ))}
      </div>
    </div>
  );
}

function ResultRow({ result }: { result: ISearchResult }) {
  const auth = useAuthContext();
  const [downloading, setDownloading] = useState(false);
  const [viewing, setViewing] = useState(false);

  const handleDownload = async (e: React.MouseEvent) => {
    e.preventDefault();
    if (downloading) return;
    setDownloading(true);
    try {
      const filename = generatePaperFilename(result);
      await downloadWatermarkedPaper(result.filelink, filename);
      toast.success('Downloaded question paper with archive attribution');
    } catch (err: any) {
      console.error('Failed to download paper:', err);
      toast.error('Failed to download question paper');
      window.open(result.filelink, '_blank');
    } finally {
      setDownloading(false);
    }
  };

  const handleView = async (e: React.MouseEvent) => {
    e.preventDefault();
    if (viewing) return;
    setViewing(true);
    try {
      await openWatermarkedPaper(result.filelink);
    } catch (err: any) {
      console.error('Failed to open paper:', err);
      window.open(result.filelink, '_blank');
    } finally {
      setViewing(false);
    }
  };

  const getSemesterTag = (sem: ISearchResult['semester']) => {
    if (!sem) return null;
    const semStr = sem.toString().toLowerCase().trim();
    if (['1', '2', '3', '4', '5', '6', '7', '8'].includes(semStr)) {
      return `Sem ${semStr}`;
    }
    if (semStr === 'odd') return 'Odd Sem';
    if (semStr === 'even') return 'Even Sem';
    return sem.toString();
  };

  const getExamTag = (exam: ISearchResult['exam']) => {
    if (!exam) return 'EXAM';
    const e = exam.toLowerCase();
    if (e === 'mid1') return 'MID 1';
    if (e === 'mid2') return 'MID 2';
    if (e === 'see') return 'SEE';
    if (e === 'supplementary') return 'SUPPLY';
    if (e === 'midsem') return 'MID';
    if (e === 'endsem') return 'SEE';
    return exam.toUpperCase();
  };

  return (
    <div className="result-row">
      <div className="row-main">
        <div className="row-headline">
          <span className="course-name">{formatCourseTitle(result.course_name)}</span>
          {result.course_code && (
            <span className="course-code-tag">{result.course_code}</span>
          )}
        </div>

        <div className="row-metadata">
          <span className="meta-tag exam">{getExamTag(result.exam)}</span>
          <span className="meta-tag year">{result.academic_year || result.year}</span>
          {result.regulation && <span className="meta-tag reg">{result.regulation}</span>}
          {result.semester && <span className="meta-tag sem">{getSemesterTag(result.semester)}</span>}
          {result.branch && <span className="meta-tag branch">{result.branch}</span>}
          {result.note && <span className="meta-tag note">{result.note}</span>}
          {auth.isAuthenticated && <span className="meta-tag id">ID: {result.id}</span>}
        </div>
      </div>

      <div className="row-actions">
        <button
          type="button"
          className="btn-download-pdf"
          onClick={handleDownload}
          disabled={downloading}
          title="Download question paper with archive attribution"
          aria-label="Download question paper"
        >
          <FaDownload className="download-icon" aria-hidden="true" />
          <span>{downloading ? 'Downloading...' : 'Download'}</span>
        </button>

        <a
          className="btn-view-pdf"
          href={result.filelink}
          onClick={handleView}
          target="_blank"
          rel="noopener noreferrer"
          title="View question paper in new tab"
        >
          <FaFilePdf className="pdf-icon" aria-hidden="true" />
          <span>{viewing ? 'Opening...' : 'View PDF'}</span>
          <FaArrowUpRightFromSquare className="ext-icon" aria-hidden="true" />
        </a>

        <button
          type="button"
          className="btn-share"
          onClick={(e) => copyLink(e, result.filelink)}
          title="Copy link to PDF"
          aria-label="Copy PDF link"
        >
          <IoShareOutline aria-hidden="true" />
        </button>

        {auth.isAuthenticated && (
          <a
            className="btn-admin-edit"
            href={`/admin?edit=${result.id}`}
            title="Edit metadata"
            target="_blank"
            rel="noopener noreferrer"
            aria-label="Edit paper"
          >
            <FaRegPenToSquare aria-hidden="true" />
          </a>
        )}
      </div>
    </div>
  );
}

export default SearchResults;
