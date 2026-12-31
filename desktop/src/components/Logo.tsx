/** The LangSweet mark, drawn as in src-tauri/icons/source/app-icon.svg. Its colours follow the theme. */
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="4 6 258 227" aria-hidden className={className}>
      <defs>
        <linearGradient id="logo-dark" x1="0.7" y1="0" x2="0.35" y2="1">
          <stop offset="0" style={{ stopColor: "var(--logo-dark-1)" }} />
          <stop offset="0.5" style={{ stopColor: "var(--logo-dark-2)" }} />
          <stop offset="1" style={{ stopColor: "var(--logo-dark-3)" }} />
        </linearGradient>
        <linearGradient id="logo-light" x1="0" y1="0.6" x2="1" y2="0.3">
          <stop offset="0" style={{ stopColor: "var(--logo-light-1)" }} />
          <stop offset="0.5" style={{ stopColor: "var(--logo-light-2)" }} />
          <stop offset="1" style={{ stopColor: "var(--logo-light-3)" }} />
        </linearGradient>
      </defs>
      <path
        fill="url(#logo-light)"
        d="M70.2 183.4C98 154 143 136 185 136C226 136 258.3 148 258.3 166.4C258.3 180 243 189.6 223 197.4C190 210.2 131 229.2 96 229.2C84 229.2 76 227.6 66 225C55 215 58 195 70.2 183.4Z"
      />
      <path
        fill="url(#logo-dark)"
        d="M69.3 226C33.6 219 7.2 186.8 7.2 147.5C7.2 71 97.4 8.7 139.9 8.7C156.6 8.7 162.3 19.4 162.3 36.7C162.3 80.1 101.2 122.1 70.2 183.4C61.7 200 59 213 69.3 226Z"
      />
      <path
        fill="#FFC0A7"
        d="M153.7 112.8C159.9 88.3 192.5 51.6 235.1 51.6C251.2 51.6 258.2 55.3 258 62.8C257.4 82.8 224.5 119 186.1 119C175.9 119 166.1 118.9 157.8 118.8C154.4 118.7 153 116.4 153.7 112.8Z"
      />
    </svg>
  )
}
