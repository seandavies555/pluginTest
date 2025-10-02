import React, { useEffect, useRef, useCallback } from 'react';
import styles from './StfGraph.module.css';

interface StfGraphProps {
  data: [number, number][];
  chainData?: [number, number][];
  diffData?: [number, number][];
  width: number;
  height: number;
}

const StfGraphLegend: React.FC = () => {
  return (
    <div className={styles.legend}>
      <div className={styles.legendItem}>
        <div className={styles.legendColorGreen} />
        <span>Current Filters</span>
      </div>
      <div className={styles.legendItem}>
        <div className={styles.legendColorRed} />
        <span>Best Tested Filters</span>
      </div>
      <div className={styles.legendItem}>
        <div className={styles.legendColorBlue} />
        <span>Measured Difference</span>
      </div>
    </div>
  );
};

export const StfGraph: React.FC<StfGraphProps> = ({
  data,
  chainData,
  diffData,
  width,
  height,
}) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  const freqToX = useCallback((freq: number, canvasWidth: number): number => {
    const minFreq = 20;
    const maxFreq = 20000;
    const logMin = Math.log10(minFreq);
    const logMax = Math.log10(maxFreq);
    const logFreq = Math.log10(Math.max(minFreq, Math.min(maxFreq, freq)));

    const padding = 50;
    return (
      padding +
      ((logFreq - logMin) / (logMax - logMin)) * (canvasWidth - padding * 2)
    );
  }, []);

  const dbToY = useCallback((db: number, canvasHeight: number): number => {
    const minDb = -20;
    const maxDb = 10;
    const normalizedDb = Math.max(minDb, Math.min(maxDb, db));

    const topPadding = 30;
    const bottomPadding = 50;
    return (
      canvasHeight -
      bottomPadding -
      ((normalizedDb - minDb) / (maxDb - minDb)) *
        (canvasHeight - topPadding - bottomPadding)
    );
  }, []);

  const drawGrid = useCallback(
    (
      ctx: CanvasRenderingContext2D,
      canvasWidth: number,
      canvasHeight: number
    ) => {
      ctx.strokeStyle = '#333';
      ctx.lineWidth = 1;

      // Frequency grid lines (logarithmic)
      const freqs = [32, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
      freqs.forEach((freq) => {
        const x = freqToX(freq, canvasWidth);
        ctx.beginPath();
        ctx.moveTo(x, 30);
        ctx.lineTo(x, canvasHeight - 50);
        ctx.stroke();

        // Frequency labels
        ctx.fillStyle = '#888';
        ctx.font = '10px sans-serif';
        ctx.textAlign = 'center';
        const label = freq >= 1000 ? freq / 1000 + 'k' : freq.toString();
        ctx.fillText(label, x, canvasHeight - 30);
      });

      // dB grid lines
      const dbs = [-20, -15, -10, -5, 0, 5, 10];
      dbs.forEach((db) => {
        const y = dbToY(db, canvasHeight);
        ctx.beginPath();
        ctx.moveTo(50, y);
        ctx.lineTo(canvasWidth - 20, y);
        ctx.stroke();

        // dB labels
        ctx.fillStyle = '#888';
        ctx.font = '10px sans-serif';
        ctx.textAlign = 'right';
        ctx.fillText(db + 'dB', 45, y + 3);
      });

      // Axis labels
      ctx.fillStyle = '#ccc';
      ctx.font = '12px sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText('Frequency (Hz)', canvasWidth / 2, canvasHeight - 15);

      ctx.save();
      ctx.translate(15, canvasHeight / 2);
      ctx.rotate(-Math.PI / 2);
      ctx.textAlign = 'center';
      ctx.fillText('Amplitude (dB)', 0, 0);
      ctx.restore();
    },
    [freqToX, dbToY]
  );

  const drawGraph = useCallback(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    // Clear canvas
    ctx.fillStyle = '#1a1a1a';
    ctx.fillRect(0, 0, canvas.width, canvas.height);

    // Draw grid
    drawGrid(ctx, canvas.width, canvas.height);

    // Draw diff data (in blue, behind everything)
    if (diffData && diffData.length > 0) {
      ctx.strokeStyle = '#00aaff';
      ctx.lineWidth = 2;
      ctx.beginPath();

      let firstPoint = true;
      diffData.forEach(([freq, value]) => {
        const x = freqToX(freq, canvas.width);
        const y = dbToY(value, canvas.height);

        if (firstPoint) {
          ctx.moveTo(x, y);
          firstPoint = false;
        } else {
          ctx.lineTo(x, y);
        }
      });

      ctx.stroke();

      // Draw points for diff
      ctx.fillStyle = '#00aaff';
      diffData.forEach(([freq, value]) => {
        const x = freqToX(freq, canvas.width);
        const y = dbToY(value, canvas.height);
        ctx.beginPath();
        ctx.arc(x, y, 2, 0, 2 * Math.PI);
        ctx.fill();
      });
    }

    // Draw best chain data (in red, behind STF)
    if (chainData && chainData.length > 0) {
      ctx.strokeStyle = '#ff0000';
      ctx.lineWidth = 2;
      ctx.beginPath();

      let firstPoint = true;
      chainData.forEach(([freq, value]) => {
        const x = freqToX(freq, canvas.width);
        const y = dbToY(value, canvas.height);

        if (firstPoint) {
          ctx.moveTo(x, y);
          firstPoint = false;
        } else {
          ctx.lineTo(x, y);
        }
      });

      ctx.stroke();

      // Draw points for chain
      ctx.fillStyle = '#ff0000';
      chainData.forEach(([freq, value]) => {
        const x = freqToX(freq, canvas.width);
        const y = dbToY(value, canvas.height);
        ctx.beginPath();
        ctx.arc(x, y, 2, 0, 2 * Math.PI);
        ctx.fill();
      });
    }

    // Draw STF data (on top)
    if (data.length > 0) {
      ctx.strokeStyle = '#00ff88';
      ctx.lineWidth = 2;
      ctx.beginPath();

      let firstPoint = true;
      data.forEach(([freq, value]) => {
        const x = freqToX(freq, canvas.width);
        const y = dbToY(value, canvas.height);

        if (firstPoint) {
          ctx.moveTo(x, y);
          firstPoint = false;
        } else {
          ctx.lineTo(x, y);
        }
      });

      ctx.stroke();

      // Draw points
      ctx.fillStyle = '#00ff88';
      data.forEach(([freq, value]) => {
        const x = freqToX(freq, canvas.width);
        const y = dbToY(value, canvas.height);
        ctx.beginPath();
        ctx.arc(x, y, 2, 0, 2 * Math.PI);
        ctx.fill();
      });
    }
  }, [data, chainData, diffData, freqToX, dbToY, drawGrid]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (canvas) {
      canvas.width = width;
      canvas.height = height;
      drawGraph();
    }
  }, [width, height, drawGraph]);

  return (
    <div className={styles.graphContainer}>
      <div className={styles.container}>
        <canvas ref={canvasRef} className={styles.canvas} />
        <div className={styles.legendOverlay}>
          <StfGraphLegend />
        </div>
      </div>{' '}
    </div>
  );
};
