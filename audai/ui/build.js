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
  });

  // Get the bundled JS
  const js = result.outputFiles[0].text;

  // Read HTML template
  const html = fs.readFileSync('index.html', 'utf8');

  // Insert JS into HTML before closing body tag
  const finalHtml = html.replace('</body>', `<script>${js}</script>\n</body>`);

  // Write single HTML file
  fs.writeFileSync('../src/gui.html', finalHtml);

  console.log('Built single HTML file: ../src/gui.html');
}

build().catch(console.error);
