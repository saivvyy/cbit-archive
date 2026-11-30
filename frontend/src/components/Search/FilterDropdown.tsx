import { useState, useRef, useEffect, KeyboardEvent } from 'react';
import { FaChevronDown, FaCheck } from 'react-icons/fa6';
import './filter_dropdown.scss';

export interface IFilterOption {
  value: string;
  title: string;
  code?: string;
}

export interface IFilterDropdownProps {
  id: string;
  value: string;
  options: IFilterOption[];
  onChange: (value: string) => void;
  ariaLabel?: string;
  alignMenu?: 'left' | 'right';
  className?: string;
}

export function FilterDropdown({
  id,
  value,
  options,
  onChange,
  ariaLabel,
  alignMenu = 'left',
  className = '',
}: IFilterDropdownProps) {
  const [isOpen, setIsOpen] = useState(false);
  const selectedIndex = options.findIndex((opt) => opt.value === value);
  const [highlightedIndex, setHighlightedIndex] = useState(selectedIndex >= 0 ? selectedIndex : 0);

  const containerRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listboxRef = useRef<HTMLDivElement>(null);
  const optionRefs = useRef<(HTMLButtonElement | null)[]>([]);

  useEffect(() => {
    function handleClickOutside(event: MouseEvent | TouchEvent) {
      if (containerRef.current && !containerRef.current.contains(event.target as Node)) {
        setIsOpen(false);
      }
    }

    function handleKeyDownGlobal(event: globalThis.KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault();
        setIsOpen(false);
        triggerRef.current?.focus();
      }
    }

    if (isOpen) {
      document.addEventListener('mousedown', handleClickOutside);
      document.addEventListener('click', handleClickOutside);
      document.addEventListener('touchstart', handleClickOutside);
      document.addEventListener('keydown', handleKeyDownGlobal);
    }

    return () => {
      document.removeEventListener('mousedown', handleClickOutside);
      document.removeEventListener('click', handleClickOutside);
      document.removeEventListener('touchstart', handleClickOutside);
      document.removeEventListener('keydown', handleKeyDownGlobal);
    };
  }, [isOpen]);

  // Keep highlighted index in sync when selection changes externally (e.g. Reset filters)
  useEffect(() => {
    const idx = options.findIndex((opt) => opt.value === value);
    if (idx >= 0) {
      setHighlightedIndex(idx);
    }
  }, [value, options]);

  // Scroll highlighted item into view when navigating with keyboard
  useEffect(() => {
    if (isOpen && optionRefs.current[highlightedIndex]) {
      optionRefs.current[highlightedIndex]?.scrollIntoView({ block: 'nearest' });
    }
  }, [highlightedIndex, isOpen]);

  const handleSelect = (val: string) => {
    onChange(val);
    setIsOpen(false);
    triggerRef.current?.focus();
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (!isOpen) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        setIsOpen(true);
      }
      return;
    }

    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        setHighlightedIndex((prev) => (prev + 1) % options.length);
        break;
      case 'ArrowUp':
        e.preventDefault();
        setHighlightedIndex((prev) => (prev - 1 + options.length) % options.length);
        break;
      case 'Home':
        e.preventDefault();
        setHighlightedIndex(0);
        break;
      case 'End':
        e.preventDefault();
        setHighlightedIndex(options.length - 1);
        break;
      case 'Enter':
      case ' ':
        e.preventDefault();
        if (options[highlightedIndex]) {
          handleSelect(options[highlightedIndex].value);
        }
        break;
      case 'Escape':
        e.preventDefault();
        setIsOpen(false);
        triggerRef.current?.focus();
        break;
      case 'Tab':
        setIsOpen(false);
        break;
      default:
        break;
    }
  };

  const selectedOption = options.find((opt) => opt.value === value) || options[0] || { value: '', title: '' };

  return (
    <div
      ref={containerRef}
      className={`filter-dropdown-container ${id}-dropdown-container ${id === 'branch' ? 'dept-dropdown-container' : ''} ${className}`}
      onKeyDown={handleKeyDown}
    >
      <button
        ref={triggerRef}
        type="button"
        id={id}
        className={`filter-dropdown-trigger ${id}-dropdown-trigger ${id === 'branch' ? 'dept-dropdown-trigger' : ''} ${isOpen ? 'open' : ''}`}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-controls={`${id}-listbox`}
        aria-label={ariaLabel || `Filter by ${id}`}
        onClick={() => {
          setIsOpen((prev) => !prev);
          if (!isOpen && selectedIndex >= 0) {
            setHighlightedIndex(selectedIndex);
          }
        }}
      >
        <div className="trigger-content">
          <span className="trigger-text">{selectedOption.title}</span>
        </div>
        <FaChevronDown
          className={`trigger-chevron ${isOpen ? 'open' : ''}`}
          aria-hidden="true"
        />
      </button>

      {isOpen && (
        <div
          ref={listboxRef}
          id={`${id}-listbox`}
          role="listbox"
          aria-label={ariaLabel || `${id} options`}
          className={`filter-dropdown-menu ${alignMenu === 'right' ? 'align-right' : ''} ${id}-dropdown-menu ${id === 'branch' ? 'dept-dropdown-menu' : ''}`}
          tabIndex={-1}
        >
          {options.map((opt, i) => {
            const isSelected = opt.value === value;
            const isHighlighted = i === highlightedIndex;

            return (
              <button
                key={opt.value || 'all'}
                ref={(el) => (optionRefs.current[i] = el)}
                type="button"
                role="option"
                id={`${id}-option-${opt.value || 'all'}`}
                aria-selected={isSelected}
                className={`filter-option-item ${id}-option-item ${id === 'branch' ? 'dept-option-item' : ''} ${isSelected ? 'selected' : ''} ${isHighlighted ? 'highlighted' : ''}`}
                onClick={() => handleSelect(opt.value)}
                onMouseEnter={() => setHighlightedIndex(i)}
              >
                <div className="filter-option-content">
                  <span className="filter-option-name">{opt.title}</span>
                  {opt.code && <span className="filter-option-code">{opt.code}</span>}
                </div>
                {isSelected && (
                  <FaCheck className={`filter-check-icon ${id === 'branch' ? 'dept-check-icon' : ''}`} aria-hidden="true" />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

export default FilterDropdown;
