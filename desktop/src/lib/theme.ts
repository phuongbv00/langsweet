/** Follows the OS light/dark appearance (shadcn's `.dark` class). */
export function followSystemTheme() {
  const query = window.matchMedia("(prefers-color-scheme: dark)")
  const apply = () => document.documentElement.classList.toggle("dark", query.matches)
  apply()
  query.addEventListener("change", apply)
}

export const isMac = navigator.userAgent.includes("Mac")
