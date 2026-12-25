const path = require('path');
const { DefinePlugin } = require('webpack');
const CopyPlugin = require('copy-webpack-plugin');
const MiniCssExtractPlugin = require('mini-css-extract-plugin');
const TerserPlugin = require('terser-webpack-plugin');

const publicOrigin = process.env.LINGGAN_BUILD_PUBLIC === '1' ? 'https://intelligence.lingganboom.fun' : '';

module.exports = {
  entry: {
    content: './src/content/index.js',
    background: './src/linggan/background.js',
    'media-worker': './src/linggan/mediaWorker.js',
    popup: './src/popup/index.jsx',
    sidepanel: './src/sidepanel/index.jsx',
    dashboard: './src/dashboard/index.jsx',
  },
  output: {
    path: path.resolve(__dirname, publicOrigin ? 'dist-public' : 'dist'),
    filename: '[name].js',
    chunkFilename: '[name].chunk.js',
    publicPath: '',
    clean: true,
  },
  module: {
    rules: [
      {
        test: /\.jsx?$/,
        exclude: /node_modules/,
        use: {
          loader: 'babel-loader',
          options: {
            presets: ['@babel/preset-react'],
          },
        },
      },
      {
        test: /\.css$/,
        use: [MiniCssExtractPlugin.loader, 'css-loader'],
      },
    ],
  },
  plugins: [
    new DefinePlugin({
      __LINGGAN_PUBLIC_BROWSER_ORIGIN__: JSON.stringify(publicOrigin),
      __LINGGAN_PILOT_CACHED_DETAIL_CONTINUATION__: Boolean(publicOrigin),
    }),
    new MiniCssExtractPlugin({
      filename: '[name].css',
    }),
    new CopyPlugin({
      patterns: [
        {
          from: 'manifest.json',
          to: 'manifest.json',
          transform(content) {
            if (!publicOrigin) return content;
            const manifest = JSON.parse(content.toString());
            manifest.name += '（正式）';
            manifest.host_permissions = manifest.host_permissions.map((host) =>
              host === 'http://localhost:3001/*' ? publicOrigin + '/*' : host);
            return JSON.stringify(manifest, null, 2);
          },
        },
        { from: 'src/popup/popup.html', to: 'popup.html' },
        { from: 'src/sidepanel/sidepanel.html', to: 'sidepanel.html' },
        { from: 'src/dashboard/dashboard.html', to: 'dashboard.html' },
        { from: 'src/linggan/media-worker.html', to: 'media-worker.html' },
        {
          // The local ZIP must rebuild from the same LIDS revision even after Web changes.
          from: publicOrigin ? '../../apps/web/src/styles/lids_tokens.css' : 'release-inputs/lids-tokens.css',
          to: 'themes/lids-tokens.css',
        },
        { from: 'src/popup/popup.css', to: 'popup.css' },
        { from: 'src/sidepanel/sidepanel.css', to: 'sidepanel.css' },
        { from: 'src/dashboard/dashboard.css', to: 'dashboard.css' },
        { from: 'src/themes/ac-ui/popup.css', to: 'themes/ac-ui/popup.css' },
        { from: 'src/injected', to: 'injected' },
        { from: 'src/assets', to: '.', globOptions: { ignore: ['**/.gitkeep'] } },
      ],
    }),
  ],
  resolve: {
    extensions: ['.js', '.jsx'],
  },
  optimization: {
    minimize: true,
    minimizer: [
      new TerserPlugin({
        terserOptions: {
          keep_fnames: /persistNavigatedTaskTabsSnapshot/,
        },
      }),
    ],
    splitChunks: {
      chunks(chunk) {
        return chunk.name !== 'background';
      },
      cacheGroups: {
        default: false,
        defaultVendors: false,
        vendor: {
          test: /[\\/]node_modules[\\/](react|react-dom|scheduler)[\\/]/,
          name: 'vendor',
          chunks(chunk) {
            return chunk.name !== 'background';
          },
        },
      },
    },
  },
  devtool: 'cheap-module-source-map',
};
