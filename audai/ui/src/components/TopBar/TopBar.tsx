import React from 'react';
import styles from './TopBar.module.css';
import { BestFiltersInfo } from '../BestFiltersInfo/BestFiltersInfo';

import { FilterInfo } from '../../types';

interface TopBarProps {
  toggleBypass: () => void;
  bypassed: boolean;
  togglePause: () => void;
  paused: boolean;
  filters: FilterInfo[];
  score: number | null;
}

export const TopBar: React.FC<TopBarProps> = ({
  toggleBypass,
  bypassed,
  togglePause,
  paused,
  filters,
  score,
}) => {
  return (
    <div className={styles.controlsBar}>
      <div className={styles.buttonGroup}>
        <button
          onClick={toggleBypass}
          className={`${styles.controlButton} ${
            bypassed ? styles.controlButtonActive : ''
          }`}
        >
          Bypass
        </button>

        <button
          onClick={togglePause}
          className={`${styles.controlButton} ${
            paused ? styles.controlButtonActive : ''
          }`}
        >
          Pause Evolution
        </button>
      </div>

      <BestFiltersInfo filters={filters} score={score} />
    </div>
  );
};
