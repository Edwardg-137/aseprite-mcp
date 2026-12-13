# Knowledge

Las skills y las guías de proyecto son Markdown. El servidor y Live Studio leen la misma carpeta.

## Dónde está

1. `ASEPRITE_KNOWLEDGE_DIR`, si está definida y no está vacía.
2. Si no, `.aseprite-mcp/knowledge` dentro del repositorio git del directorio actual, cuando esa carpeta ya existe.
3. Si no, `~/.aseprite-mcp/knowledge`.

La carpeta del repositorio no se crea sola. La primera lectura crea `skills/`, `projects/` y, si faltan, las skills `character`, `idle`, `environment` y `general`. Un archivo que ya existe no se reescribe.

## Layout

```text
knowledge/
├── skills/
│   ├── character.md
│   └── refs/
└── projects/
    └── demo/
        ├── project.md
        ├── notas.md
        └── refs/
```

`skills/<nombre>.md` es una skill. Puede vivir en una subcarpeta (`skills/equipo/nota.md`, slug `equipo/nota`). `projects/<proyecto>/project.md` es la guía del proyecto. Cualquier otro `.md` de esa carpeta es otra guía: `notas.md` tiene la ruta `demo/notas`.

## Frontmatter

```markdown
---
title: "Caminata"
tags: [personaje, ciclo]
skills: [character, idle]
refs: [refs/ciclo.png]
---

El último frame enlaza con el primero.
```

`skills` y los `[[wiki-links]]` del cuerpo enlazan otras skills. `[[demo/notas]]` apunta a una guía bajo `projects/`. El nombre pelado, `[[idle]]`, busca primero una skill. Un enlace con `..` no sale de la carpeta.

Las referencias son archivos que ya existen: `.aseprite`, `.ase`, `.png`, `.gif` o un vídeo. Van en `refs/` junto al `.md` y se citan como `refs/<nombre>`. En Live Studio se sueltan sobre el documento abierto; si el nombre ya está, no se sustituye.

## Desde Live Studio

`aseprite-mcp studio` abre el editor. La pestaña Knowledge lista skills y proyectos, guarda el formulario sin escribir el YAML a mano, muestra el grafo y los enlaces rotos, y al escribir `[[` sugiere skills y guías. La vista del agente muestra la hoja de contacto de una referencia.

## Desde el MCP

`list_knowledge` enumera. `get_knowledge` lee una skill y sus enlaces, o el contexto de un proyecto si pasas `project`. No combina las dos lecturas en la misma llamada. `save_skill` y `save_project_guide` escriben el Markdown. `view_reference` inspecciona una referencia y devuelve la hoja de contacto y los metadatos.
