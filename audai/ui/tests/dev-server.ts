import esbuild from 'esbuild';
import http from 'http';
import fs from 'fs';

const PORT = 3000;

// Create esbuild context for dev server
async function startDevServer(): Promise<void> {
  // Build the bundle first
  const result = await esbuild.build({
    entryPoints: ['src/index.tsx'],
    bundle: true,
    minify: false,
    format: 'iife',
    write: false,
    jsx: 'automatic',
    outdir: 'dist',
    loader: {
      '.css': 'local-css',
    },
  });

  let js = '';
  let css = '';

  for (const file of result.outputFiles ?? []) {
    if (file.path.endsWith('.js')) {
      js = file.text;
    } else if (file.path.endsWith('.css')) {
      css = file.text;
    }
  }

  // Create HTTP server
  const server = http.createServer((req, res) => {
    if (req.url === '/' || req.url === '/index.html') {
      const html = fs.readFileSync('index.html', 'utf8');
      let finalHtml = html;

      if (css) {
        finalHtml = finalHtml.replace(
          '</head>',
          `<style>${css}</style>\n</head>`
        );
      }
      finalHtml = finalHtml.replace(
        '</body>',
        `<script>${js}</script>\n</body>`
      );

      res.writeHead(200, { 'Content-Type': 'text/html' });
      res.end(finalHtml);
    } else {
      res.writeHead(404);
      res.end('Not Found');
    }
  });

  server.listen(PORT, () => {
    console.log(`Dev server running at http://localhost:${PORT}`);
  });

  // Graceful shutdown
  process.on('SIGTERM', () => {
    server.close(() => {
      console.log('Dev server closed');
      process.exit(0);
    });
  });
}

startDevServer().catch((error: unknown) => {
  console.error('Failed to start dev server:', error);
  process.exit(1);
});
