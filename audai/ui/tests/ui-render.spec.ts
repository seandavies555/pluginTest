import { test, expect } from '@playwright/test';

test.describe('Audai UI Rendering', () => {
  test('should render UI and capture console logs', async ({ page }) => {
    // Collect all console messages
    const consoleMessages: string[] = [];
    page.on('console', (msg) => {
      const type = msg.type();
      const text = msg.text();
      const log = `[${type.toUpperCase()}] ${text}`;
      consoleMessages.push(log);
      console.log(log);
    });

    // Collect page errors
    page.on('pageerror', (error) => {
      const log = `[ERROR] ${error.message}`;
      consoleMessages.push(log);
      console.error(log);
    });

    // Navigate to the page
    await page.goto('/');

    // Wait for React to mount
    await page.waitForSelector('#root', { timeout: 10000 });

    // Take a screenshot of the rendered UI
    await page.screenshot({
      path: 'tests/screenshots/ui-render.png',
      fullPage: true,
    });

    // Check that the root element has content
    const rootContent = await page.locator('#root').innerHTML();
    expect(rootContent.length).toBeGreaterThan(0);

    // Log all collected messages
    console.log('\n=== All Console Messages ===');
    consoleMessages.forEach((msg) => console.log(msg));
    console.log('=== End Console Messages ===\n');

    // Optional: Check for specific UI elements
    // Uncomment and modify based on your actual UI structure
    // await expect(page.locator('.top-bar')).toBeVisible();
  });

  test('should capture UI with headed mode for inspection', async ({
    page,
  }) => {
    // This test is useful when running with --headed flag
    const consoleMessages: string[] = [];

    page.on('console', (msg) => {
      const type = msg.type();
      const text = msg.text();
      console.log(`[${type.toUpperCase()}] ${text}`);
      consoleMessages.push(`[${type}] ${text}`);
    });

    page.on('pageerror', (error) => {
      console.error(`[PAGE ERROR] ${error.message}`);
      consoleMessages.push(`[ERROR] ${error.message}`);
    });

    await page.goto('/');
    await page.waitForSelector('#root');

    // Take screenshot
    await page.screenshot({
      path: 'tests/screenshots/ui-inspection.png',
      fullPage: true,
    });

    // Keep page open for inspection in headed mode
    // You can add breakpoints here when running with --headed --debug
    const hasContent = await page.locator('#root').count();
    expect(hasContent).toBe(1);
  });

  test('should measure render performance', async ({ page }) => {
    await page.goto('/');

    // Measure page load timing
    const timing = await page.evaluate(() => {
      const perfData = window.performance.timing;
      return {
        loadTime: perfData.loadEventEnd - perfData.navigationStart,
        domReady: perfData.domContentLoadedEventEnd - perfData.navigationStart,
        renderTime: perfData.domComplete - perfData.domLoading,
      };
    });

    console.log('Performance Metrics:');
    console.log(`  Load Time: ${timing.loadTime}ms`);
    console.log(`  DOM Ready: ${timing.domReady}ms`);
    console.log(`  Render Time: ${timing.renderTime}ms`);

    await page.screenshot({
      path: 'tests/screenshots/performance-test.png',
      fullPage: true,
    });
  });
});
