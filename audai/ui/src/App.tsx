import React, { useState, useEffect, useCallback } from 'react';
import { StfGraph } from './components/StfGraph/StfGraph';
import styles from './App.module.css';

import {
  PluginMessage,
  ParamChangeMessage,
  SetSizeMessage,
  StfDataMessage,
  BypassStateMessage,
  PauseStateMessage,
  BestChainMessage,
  SetSizeAction,
  SetBypassAction,
  SetPauseAction,
  sendToPlugin,
  FilterInfo as FilterInfoType,
} from './types';
import { TopBar } from './components/TopBar/TopBar';

const App: React.FC = () => {
  const [size, setSize] = useState({ width: 800, height: 600 });
  const [stfData, setStfData] = useState<[number, number][]>([]);
  const [chainData, setChainData] = useState<[number, number][]>([]);
  const [diffData, setDiffData] = useState<[number, number][]>([]);
  const [filters, setFilters] = useState<FilterInfoType[]>([]);
  const [score, setScore] = useState<number | null>(null);
  const [bypassed, setBypassed] = useState(false);
  const [paused, setPaused] = useState(false);
  const [isResizing, setIsResizing] = useState(false);
  const [resizeStart, setResizeStart] = useState({
    x: 0,
    y: 0,
    width: 0,
    height: 0,
  });

  const handlePluginMessage = useCallback((msg: PluginMessage) => {
    switch (msg.type) {
      case 'param_change': {
        const paramMsg = msg as ParamChangeMessage;
        if (paramMsg.param === 'gain') {
          // setGainValue(paramMsg.value);
          // setGainText(paramMsg.text);
        }
        break;
      }
      case 'set_size': {
        const sizeMsg = msg as SetSizeMessage;
        setSize({ width: sizeMsg.width, height: sizeMsg.height });
        break;
      }
      case 'stf_data': {
        const stfMsg = msg as StfDataMessage;
        setStfData(stfMsg.points || []);
        break;
      }
      case 'bypass_state': {
        const bypassMsg = msg as BypassStateMessage;
        setBypassed(bypassMsg.bypassed);
        break;
      }
      case 'pause_state': {
        const pauseMsg = msg as PauseStateMessage;
        setPaused(pauseMsg.paused);
        break;
      }
      case 'best_chain': {
        const chainMsg = msg as BestChainMessage;
        setChainData(chainMsg.points || []);
        setDiffData(chainMsg.diff || []);
        setScore(chainMsg.score);
        setFilters(chainMsg.filters || []);
        break;
      }
    }
  }, []);

  const handleCornerResize = useCallback(
    (event: React.MouseEvent) => {
      setIsResizing(true);
      setResizeStart({
        x: event.clientX,
        y: event.clientY,
        width: size.width,
        height: size.height,
      });
    },
    [size]
  );

  const handleMouseMove = useCallback(
    (event: MouseEvent) => {
      if (isResizing) {
        const deltaX = event.clientX - resizeStart.x;
        const deltaY = event.clientY - resizeStart.y;
        const newWidth = Math.max(400, resizeStart.width + deltaX);
        const newHeight = Math.max(300, resizeStart.height + deltaY);

        setSize({ width: newWidth, height: newHeight });
        sendToPlugin({
          type: 'SetSize',
          width: newWidth,
          height: newHeight,
        } as SetSizeAction);
      }
    },
    [isResizing, resizeStart]
  );

  const handleMouseUp = useCallback(() => {
    setIsResizing(false);
  }, []);

  useEffect(() => {
    // Set up the plugin message handler
    window.onPluginMessage = handlePluginMessage;

    // Initialize plugin
    sendToPlugin({ type: 'Init' });

    // Set up mouse events for resizing
    document.addEventListener('mousemove', handleMouseMove);
    document.addEventListener('mouseup', handleMouseUp);

    return () => {
      document.removeEventListener('mousemove', handleMouseMove);
      document.removeEventListener('mouseup', handleMouseUp);
    };
  }, [handlePluginMessage, handleMouseMove, handleMouseUp]);

  const toggleBypass = useCallback(() => {
    const newBypassState = !bypassed;
    setBypassed(newBypassState);
    sendToPlugin({
      type: 'SetBypass',
      bypassed: newBypassState,
    } as SetBypassAction);
  }, [bypassed]);

  const togglePause = useCallback(() => {
    const newPauseState = !paused;
    setPaused(newPauseState);
    sendToPlugin({
      type: 'SetPause',
      paused: newPauseState,
    } as SetPauseAction);
  }, [paused]);

  return (
    <div className={styles.container}>
      <TopBar
        toggleBypass={toggleBypass}
        bypassed={bypassed}
        togglePause={togglePause}
        paused={paused}
        filters={filters}
        score={score}
      />

      <StfGraph
        data={stfData}
        chainData={chainData}
        diffData={diffData}
        width={size.width}
        height={size.height - 100} // Account for controls height
      />

      {/* Corner resize handle */}
      <div onMouseDown={handleCornerResize} className={styles.resizeHandle}>
        <svg viewBox="0 0 10 10" width="10" height="10">
          <path d="M 10 0 L 10 10 L 0 10 Z" fill="#ccc" />
        </svg>
      </div>
    </div>
  );
};

export default App;
