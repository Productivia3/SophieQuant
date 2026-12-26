import { useEffect, useId, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { glossaryById } from '../lib/glossary'

/**
 * Ayuda contextual discreta: un «?» pequeño y gris junto al término.
 * Al pulsarlo se abre la explicación corta en el sitio, sin salir de la
 * pantalla; dentro, en letra pequeña, un «ver más» lleva a Documentación.
 * Si no se toca, casi no se nota (petición expresa de Jesús).
 */
export function HelpTip({ termId }: { termId: string }) {
  const term = glossaryById.get(termId)
  const [open, setOpen] = useState(false)
  const wrapRef = useRef<HTMLSpanElement>(null)
  const popId = useId()

  useEffect(() => {
    if (!open) return
    const onDoc = (e: MouseEvent) => {
      if (!wrapRef.current?.contains(e.target as Node)) setOpen(false)
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false)
    }
    document.addEventListener('mousedown', onDoc)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDoc)
      document.removeEventListener('keydown', onKey)
    }
  }, [open])

  if (!term) return null
  return (
    <span ref={wrapRef} className="relative inline-flex align-middle">
      <button
        type="button"
        aria-label={`Qué es ${term.term}`}
        aria-expanded={open}
        aria-controls={popId}
        onClick={e => { e.stopPropagation(); setOpen(o => !o) }}
        className="ml-0.5 inline-flex h-3.5 w-3.5 items-center justify-center rounded-full text-[10px] leading-none text-muted/70 hover:text-text focus-visible:text-text"
      >
        ?
      </button>
      {open && (
        <span
          id={popId}
          role="note"
          className="absolute left-0 top-full z-50 mt-1 block w-64 rounded-md border border-border bg-surface p-2.5 text-left shadow-pop"
        >
          <span className="block text-xs font-semibold text-text">{term.term}</span>
          <span className="mt-0.5 block text-xs font-normal normal-case text-muted">{term.short}</span>
          <Link
            to={`/docs?termino=${term.id}`}
            className="mt-1.5 inline-block text-[11px] text-muted underline-offset-2 hover:text-text hover:underline"
            onClick={() => setOpen(false)}
          >
            ver más
          </Link>
        </span>
      )}
    </span>
  )
}
