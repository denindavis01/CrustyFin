/** @type {import('tailwindcss').Config} */
export default {
  content: [
    "./index.html",
    "./src/**/*.{js,ts,jsx,tsx}",
  ],
  darkMode: 'class',
  theme: {
    extend: {
      colors: {
        canvas: '#0D0D0F',
        surface: {
          DEFAULT: '#17171A',
          hover: '#222226',
          muted: '#121214',
        },
        lime: {
          DEFAULT: '#A3E635',
          light: '#BEF264',
          dim: '#4D7C0F',
        },
        orange: {
          DEFAULT: '#F97316',
          light: '#FB923C',
          dim: '#C2410C',
        },
      },
      borderRadius: {
        '3xl': '24px',
        '4xl': '32px',
      },
      fontFamily: {
        sans: [
          'Outfit',
          'Cabinet Grotesk',
          '-apple-system',
          'BlinkMacSystemFont',
          'Segoe UI Variable Display',
          'Segoe UI',
          'Roboto',
          'sans-serif'
        ],
        mono: [
          'JetBrains Mono',
          'Geist Mono',
          'ui-monospace',
          'SFMono-Regular',
          'Consolas',
          'monospace'
        ],
      },
    },
  },
  plugins: [],
};
