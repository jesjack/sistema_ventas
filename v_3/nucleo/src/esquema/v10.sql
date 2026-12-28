-- Esquema de la v3, versión 10: cambios de prenda (2026-12-28). Cada ticket impreso lleva un código
-- de barras propio (`codigo_ticket`, con dígitos al azar: no se puede adivinar el de otra venta). Un
-- cambio es una venta nueva con un renglón que resta ("Regresa: …"); la venta original no se toca.
-- Aquí queda qué pieza de qué venta regresó y cómo se autorizó (quién: la sesión de `venta_id`).
ALTER TABLE ventas ADD COLUMN codigo_ticket TEXT;
CREATE UNIQUE INDEX ventas_codigo_ticket ON ventas (codigo_ticket) WHERE codigo_ticket IS NOT NULL;
CREATE TABLE cambios_prenda (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    venta_id         INTEGER NOT NULL REFERENCES ventas(id),
    item_original_id INTEGER NOT NULL REFERENCES venta_items(id),
    cantidad         INTEGER NOT NULL CHECK (cantidad > 0),
    autorizacion     TEXT NOT NULL CHECK (autorizacion IN ('mezclilla', 'permiso', 'codigo'))
);
CREATE INDEX cambios_prenda_item ON cambios_prenda (item_original_id);
