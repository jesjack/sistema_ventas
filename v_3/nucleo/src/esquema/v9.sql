-- Esquema de la v3, versión 9: permiso "editar_codigos" (2026-12-16). La tabla de la versión 2 solo
-- aceptaba los tres permisos de entonces (CHECK), y SQLite no deja cambiar un CHECK: se rehace la
-- tabla conservando lo que tenía.
CREATE TABLE permisos_usuario_v9 (
    usuario_id INTEGER NOT NULL REFERENCES usuarios_sistema(id) ON DELETE CASCADE,
    permiso    TEXT NOT NULL CHECK (permiso IN ('desarrollador', 'abrir_caja_sin_limite', 'empleada', 'editar_codigos')),
    PRIMARY KEY (usuario_id, permiso)
);
INSERT INTO permisos_usuario_v9 (usuario_id, permiso) SELECT usuario_id, permiso FROM permisos_usuario;
DROP TABLE permisos_usuario;
ALTER TABLE permisos_usuario_v9 RENAME TO permisos_usuario;
