const paths = {
  arrow:'M4 12h16m-6-6 6 6-6 6',
  back:'M20 12H4m6-6-6 6 6 6',
  plus:'M4 12h16M12 4v16',
  x:'M5 5l14 14M19 5 5 19',
  check:'m4 12 5 5L20 6',
  write:'M14 5 3 16v5h5L21 8l-5-5-2 2Zm-1 1 5 5M13 21h8',
  book:'M5 3h14v18l-7-5-7 5Z',
  search:'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6',
  help:'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9a3 3 0 1 1 4 3l-1 1v1m0 3v.1',
  expand:'M4 9V4h5m6 0h5v5m0 6v5h-5M9 20H4v-5',
  pic:'M3 3h18v18H3zM3 17l6-6 4 4 3-3 5 5M16 7h.1v.1H16z',
  grid:'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  stack:'m2 7 10-5 10 5-10 5zm0 5 10 5 10-5M2 17l10 5 10-5',
  talk:'M3 4h18v13H10l-6 4v-4H3zM8 9h8m-8 4h4',
  link:'M7 17 17 7M8 6h10v10',
  eye:'M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  download:'M12 3v12m-5-5 5 5 5-5M4 15v6h16v-6',
  pin:'m14 3 7 7-3 1-5 5v4l-9-9h4l5-5zM9 15l-6 6',
  archive:'M3 4h18v4H3zM5 8v12h14V8M10 12h4',
  copy:'M8 8h13v13H8zM4 16H3V3h13v1',
  left:'m15 5-7 7 7 7',
  right:'m9 5 7 7-7 7',
  clock:'M22 12A10 10 0 1 1 2 12a10 10 0 1 1 20 0M12 6v6l4 2',
  note:'M5 2h10l4 4v16H5zM9 10h6m-6 4h6m-6 4h4',
  lift:'M5 19 19 5 M6 5h13v13',
  up:'M5 15l7-7 7 7',
  down:'M5 9l7 7 7-7',
  fresh:'M20 10a8 8 0 1 0-1 7 M20 4v6h-6',
  cut:'M5 4v16l7-4 7 4V4z M9 9h6 M12 6v6',
  mini:'M8 4H4v16h16V4h-4 M8 12h8 M12 8v8',
  save:'M5 4v16l7-4 7 4V4z',
  zoom:'M10 3a7 7 0 1 0 0 14 7 7 0 1 0 0-14 M15 15l6 6 M7 10h6 M10 7v6',
  spark:'M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9Z',
  wand:'M15 4V2m0 14v-2M8 9h2m10 0h2m-4.2-4.2L19 3.6M10.8 13.2 4 20',
  target:'M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20m0 4a6 6 0 1 0 0 12 6 6 0 1 0 0-12m0 4a2 2 0 1 0 0 4 2 2 0 1 0 0-4',
  align:'M4 6h16M4 12h11M4 18h14',
  phone:'M7 2h10a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm5 16h.01'
}

export function StudioIcon({ name, size = 15 }: { name: keyof typeof paths; size?: number }) {
  return <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
    strokeWidth="1.7" strokeLinejoin="round" strokeLinecap="round"><path d={paths[name]} /></svg>;
}
