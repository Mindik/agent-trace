import 'vue'

// SourceIcon passes the profile name through Icon to its root SVG element.
declare module 'vue' {
  interface SVGAttributes {
    title?: string
  }
}
