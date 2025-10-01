const esbuild = require('esbuild');
const fs = require('fs');

async function build() {
  // Bundle TypeScript React into a single JS string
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

  // Get the bundled JS and CSS
  let js = '';
  let css = '';

  for (const file of result.outputFiles) {
    if (file.path.endsWith('.js')) {
      js = file.text;
    } else if (file.path.endsWith('.css')) {
      css = file.text;
    }
  }

  // Read HTML template
  const html = fs.readFileSync('index.html', 'utf8');

  // Insert CSS into head and JS into body
  let finalHtml = html;
  if (css) {
    finalHtml = finalHtml.replace('</head>', `<style>${css}</style>\n</head>`);
  }
  finalHtml = finalHtml.replace('</body>', `<script>${js}</script>\n</body>`);

  // Write single HTML file
  fs.writeFileSync('../src/gui.html', finalHtml);

  console.log('Built single HTML file: ../src/gui.html');
}

build().catch(console.error);
