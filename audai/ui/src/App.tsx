import React, { useState, useEffect, useCallback } from 'react';
import { StfGraph } from './components/StfGraph';
import { Controls } from './components/Controls';
import {
  PluginMessage,
  ParamChangeMessage,
  SetSizeMessage,
  StfDataMessage,
  SetSizeAction,
  sendToPlugin,
} from './types';

const App: React.FC = () => {
  const [size, setSize] = useState({ width: 800, height: 600 });
  const [gainValue, setGainValue] = useState(0);
  const [gainText, setGainText] = useState('0.0 dB');
  const [stfData, setStfData] = useState<[number, number][]>([]);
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
          setGainValue(paramMsg.value);
          setGainText(paramMsg.text);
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

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        height: '100vh',
        padding: '10px',
        position: 'relative',
      }}
    >
      <Controls gainValue={gainValue} gainText={gainText} />

      <div
        style={{
          flex: 1,
          position: 'relative',
          background: '#1a1a1a',
          borderRadius: '5px',
          border: '1px solid #444',
          overflow: 'hidden',
        }}
      >
        <StfGraph
          data={stfData}
          width={size.width}
          height={size.height - 100} // Account for controls height
        />

        <div
          style={{
            position: 'absolute',
            top: '10px',
            right: '10px',
            background: 'rgba(0, 0, 0, 0.7)',
            color: '#fff',
            padding: '5px 10px',
            borderRadius: '3px',
            fontSize: '12px',
          }}
        >
          {stfData.length > 0
            ? `STF Data: ${stfData.length} points`
            : 'Waiting for STF data...'}
        </div>
      </div>

      {/* Corner resize handle */}
      <div
        onMouseDown={handleCornerResize}
        style={{
          position: 'absolute',
          zIndex: 2,
          bottom: 0,
          right: 0,
          width: '2rem',
          height: '2rem',
          cursor: 'nwse-resize',
        }}
      >
        <svg viewBox="0 0 10 10" width="10" height="10">
          <path d="M 10 0 L 10 10 L 0 10 Z" fill="#ccc" />
        </svg>
      </div>
    </div>
  );
};

export default App;
