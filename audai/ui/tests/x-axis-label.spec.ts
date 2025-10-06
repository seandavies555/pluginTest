import { test, expect } from '@playwright/test';

test.describe('X-Axis Label Visibility with Filters', () => {
  test('should show x-axis label when filters are displayed', async ({
    page,
  }) => {
    // Set viewport to match expected plugin window size
    await page.setViewportSize({ width: 800, height: 600 });

    // Collect console messages
    const consoleMessages: string[] = [];
    page.on('console', (msg) => {
      const type = msg.type();
      const text = msg.text();
      consoleMessages.push(`[${type}] ${text}`);
      console.log(`[${type.toUpperCase()}] ${text}`);
    });

    page.on('pageerror', (error) => {
      console.error(`[PAGE ERROR] ${error.message}`);
    });

    await page.goto('/');
    await page.waitForSelector('#root');

    // Mock plugin messages with filters data
    await page.evaluate(() => {
      // Mock sendToPlugin function
      window.sendToPlugin = (action: Record<string, unknown>) => {
        console.log('Mock sendToPlugin called with:', JSON.stringify(action));
      };

      // Wait a bit for React to initialize
      setTimeout(() => {
        if (window.onPluginMessage) {
          // Send size message to match viewport
          window.onPluginMessage({
            type: 'set_size',
            width: 800,
            height: 600,
          });

          // Send STF data (green line - current audio analysis)
          window.onPluginMessage({
            type: 'stf_data',
            points: [
              [32, -5],
              [63, -3],
              [125, -2],
              [250, 0],
              [500, 2],
              [1000, 3],
              [2000, 2],
              [4000, 0],
              [8000, -2],
              [16000, -5],
            ],
          });

          // Send best chain data with filters (red line and blue diff)
          window.onPluginMessage({
            type: 'best_chain',
            points: [
              [32, -4],
              [63, -2],
              [125, -1],
              [250, 1],
              [500, 3],
              [1000, 4],
              [2000, 3],
              [4000, 1],
              [8000, -1],
              [16000, -4],
            ],
            diff: [
              [32, -1],
              [63, -1],
              [125, -1],
              [250, 1],
              [500, 1],
              [1000, 1],
              [2000, 1],
              [4000, 1],
              [8000, -1],
              [16000, -1],
            ],
            score: 0.85,
            filters: [
              { freq: 250, gain: 2.5, q: 0.7, type: 'peak' },
              { freq: 1000, gain: 3.2, q: 1.2, type: 'peak' },
              { freq: 4000, gain: -1.5, q: 0.9, type: 'peak' },
            ],
          });

          console.log('Mocked data sent to UI (with filters)');
        }
      }, 100);
    });

    // Wait for canvas to be rendered with data
    await page.waitForTimeout(500);

    // Take screenshot (viewport only, not fullPage)
    await page.screenshot({
      path: 'tests/screenshots/x-axis-with-filters.png',
    });

    // Check canvas element
    const canvas = page.locator('canvas');
    await expect(canvas).toBeVisible();

    // Get canvas dimensions
    const canvasBox = await canvas.boundingBox();
    if (!canvasBox) {
      throw new Error('Canvas not found');
    }

    console.log(`\nViewport: 800x600`);
    console.log(`Canvas dimensions: ${canvasBox.width}x${canvasBox.height}`);
    console.log(`Canvas position: (${canvasBox.x}, ${canvasBox.y})`);
    console.log(`Canvas bottom edge: ${canvasBox.y + canvasBox.height}`);

    // Verify filters are displayed in TopBar
    const filterElements = await page.locator('text=/250|1000|4000/').count();
    console.log(`Filter frequency elements found: ${filterElements}`);

    // Check if x-axis label would be visible in viewport
    // X-axis label is drawn at canvasHeight - 15 within the canvas
    const xAxisLabelYInCanvas = canvasBox.height - 15;
    const xAxisLabelYInViewport = canvasBox.y + xAxisLabelYInCanvas;
    const isLabelInViewport = xAxisLabelYInViewport < 600;

    console.log(`\nX-axis label position:`);
    console.log(`  Within canvas: y=${xAxisLabelYInCanvas}`);
    console.log(`  In viewport: y=${xAxisLabelYInViewport}`);
    console.log(`  Visible in viewport: ${isLabelInViewport}`);

    // Assert that x-axis label is visible
    expect(isLabelInViewport).toBe(true);

    // Log console messages
    console.log('\n=== Console Messages ===');
    consoleMessages.forEach((msg) => console.log(msg));
    console.log('=== End ===\n');
  });

  test('should show x-axis label without filters', async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 });

    const consoleMessages: string[] = [];
    page.on('console', (msg) => {
      consoleMessages.push(`[${msg.type()}] ${msg.text()}`);
    });

    await page.goto('/');
    await page.waitForSelector('#root');

    // Mock only STF data without filters
    await page.evaluate(() => {
      window.sendToPlugin = (action: Record<string, unknown>) => {
        console.log('Mock sendToPlugin:', JSON.stringify(action));
      };

      setTimeout(() => {
        if (window.onPluginMessage) {
          // Send size message
          window.onPluginMessage({
            type: 'set_size',
            width: 800,
            height: 600,
          });

          window.onPluginMessage({
            type: 'stf_data',
            points: [
              [32, -5],
              [125, -2],
              [500, 2],
              [2000, 2],
              [8000, -2],
            ],
          });
          console.log('STF data sent (no filters)');
        }
      }, 100);
    });

    await page.waitForTimeout(500);

    await page.screenshot({
      path: 'tests/screenshots/x-axis-no-filters.png',
    });

    const canvas = page.locator('canvas');
    await expect(canvas).toBeVisible();

    const canvasBox = await canvas.boundingBox();
    if (canvasBox) {
      console.log(`\nWithout filters - Viewport: 800x600`);
      console.log(`Canvas: ${canvasBox.width}x${canvasBox.height}`);
      console.log(`Canvas bottom: ${canvasBox.y + canvasBox.height}`);

      const xAxisLabelY = canvasBox.y + canvasBox.height - 15;
      const isVisible = xAxisLabelY < 600;
      console.log(`X-axis label at y=${xAxisLabelY}, visible: ${isVisible}`);

      expect(isVisible).toBe(true);
    }
  });
});
