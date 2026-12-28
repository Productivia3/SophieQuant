import { Component, type ErrorInfo, type ReactNode } from 'react'

interface Props {
  children: ReactNode
}

interface State {
  error: Error | null
}

/**
 * Red de seguridad de render: si una pantalla se cae (por ejemplo, el motor
 * devuelve un campo que la interfaz no esperaba), se muestra un mensaje
 * legible con salida, en vez de dejar la app en negro. El menú sigue vivo
 * porque la frontera envuelve solo el contenido de la ruta.
 */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null }

  static getDerivedStateFromError(error: Error): State {
    return { error }
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    // Queda en la consola para poder diagnosticarlo; al usuario se le
    // enseña el mensaje en sencillo, sin la pila.
    console.error('Error de render en SophieQuant:', error, info.componentStack)
  }

  render() {
    if (!this.state.error) return this.props.children
    return (
      <div className="p-6" role="alert">
        <div className="mx-auto max-w-xl rounded-md border border-danger/40 bg-danger/10 p-4">
          <h1 className="mb-2 text-base font-semibold text-danger">
            Esta pantalla ha fallado
          </h1>
          <p className="mb-2 text-sm text-muted">
            La aplicación sigue abierta: puedes ir a otra pantalla desde el menú
            o recargar. Tus datos guardados no se han tocado.
          </p>
          <p className="mb-3 font-mono text-xs text-muted">{this.state.error.message}</p>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className="rounded-md border border-border-input bg-surface px-3 py-1.5 text-sm hover:bg-surface-raised"
              onClick={() => this.setState({ error: null })}>
              Reintentar esta pantalla
            </button>
            <button
              type="button"
              className="rounded-md border border-border-input bg-surface px-3 py-1.5 text-sm hover:bg-surface-raised"
              onClick={() => window.location.reload()}>
              Recargar la aplicación
            </button>
          </div>
        </div>
      </div>
    )
  }
}
