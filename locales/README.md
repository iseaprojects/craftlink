# Traducciones

CraftLink escribe sus textos en **inglés** dentro del código y los traduce en
caliente al idioma activo. Aquí viven los catálogos:

| Archivo | Idioma | Estado |
|---|---|---|
| `es.tsv` | Español | Completo |

El inglés es el idioma de origen: no necesita archivo, porque es lo que está
escrito en `src/*.rs`.

## Formato

Una línea por texto, con dos columnas separadas por un tabulador:

```text
texto original<TAB>traducción
```

- Las líneas vacías y las que empiezan por `#` se ignoran.
- Los saltos de línea, tabuladores y barras invertidas se escriben `\n`, `\t`,
  `\r`, `\\` y `\"`, igual que en Rust.
- Los huecos de `format!` (`{}`, `{:.1}`, `{nombre}`) se copian **tal cual** y
  **en el mismo orden** que en el original. El motor vuelve a colocar los
  valores en su sitio al traducir una línea ya montada, así que reordenarlos
  hace que esa línea se quede en inglés.

## Añadir un idioma

1. Copia `es.tsv` a `<código>.tsv` (`fr.tsv`, `de.tsv`…) y traduce la segunda
   columna. El código es el ISO 639-1, en minúsculas.
2. Añade una entrada a `IDIOMAS` en `src/i18n.rs`:

   ```rust
   Idioma {
       codigo: "fr",
       nombre: "Français",
       textos: Some(include_str!("../locales/fr.tsv")),
   },
   ```

   El orden de `IDIOMAS` es el que verá el usuario en el menú de la ventana.
3. `cargo test`. Las pruebas de `i18n::pruebas` comprueban que:
   - todas las llamadas a `t!`, `tf!`, `emit!` y `emit_err!` tienen traducción;
   - no sobra ninguna entrada que el código no use;
   - no hay claves repetidas ni columnas vacías;
   - los huecos `{}` de cada traducción coinciden con los del original.

   Si falta algo, el test dice exactamente qué texto y en qué archivo.

No hay que tocar la ventana ni la consola: el menú del globo y el comando
`language` se construyen a partir de `IDIOMAS`.

## Dónde están los textos

- `t!("texto")`: texto fijo de la interfaz o de un mensaje.
- `tf!("texto con {}", valor)`: texto con datos.
- `emit!` / `emit_err!`: líneas de registro; traducen su plantilla solas, así
  que basta con que el texto esté en el catálogo.

Los comentarios del código y los nombres de tipos y funciones siguen en
español: son documentación para quien mantiene el proyecto, no interfaz.
