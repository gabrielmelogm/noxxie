-- Usuários do PostgreSQL de produção. O deploy.sh roda este arquivo antes das
-- migrações, como o superusuário `noxxie`, pelo socket do container do banco.
-- Pode rodar quantas vezes for preciso.
--
--   noxxie          superusuário: manutenção e backup, só de dentro do container
--   noxxie_migrate  dono das tabelas: só as migrações do deploy
--   noxxie_app      API e worker: lê e grava dados, sem mudar a estrutura
\set ON_ERROR_STOP on
SET client_min_messages = warning;
BEGIN;

SELECT format('CREATE ROLE %I', name)
FROM unnest(ARRAY['noxxie_app', 'noxxie_migrate']) AS name
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = name) \gexec

ALTER ROLE noxxie_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  PASSWORD :'app_password';
ALTER ROLE noxxie_migrate LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  PASSWORD :'migrate_password';
ALTER ROLE noxxie PASSWORD :'admin_password';

REVOKE ALL ON DATABASE noxxie, postgres, template1 FROM PUBLIC;
GRANT CONNECT ON DATABASE noxxie TO noxxie_app;
-- CREATE: uma migração pode precisar de uma extensão confiável.
GRANT CONNECT, CREATE ON DATABASE noxxie TO noxxie_migrate;
ALTER SCHEMA public OWNER TO noxxie_migrate;
REVOKE ALL ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO noxxie_app;

-- O que foi criado por outro usuário (antes desta divisão, ou por um backup
-- restaurado) passa para o dono. O que pertence a uma extensão ou a uma coluna
-- acompanha quem o contém.
SELECT format('ALTER %s public.%I OWNER TO noxxie_migrate',
  CASE relkind WHEN 'S' THEN 'SEQUENCE' WHEN 'v' THEN 'VIEW'
    WHEN 'm' THEN 'MATERIALIZED VIEW' ELSE 'TABLE' END, relname)
FROM pg_class c
WHERE relnamespace = 'public'::regnamespace AND relkind IN ('r', 'p', 'v', 'm', 'S')
  AND relowner <> 'noxxie_migrate'::regrole
  AND NOT EXISTS (SELECT FROM pg_depend d WHERE d.classid = 'pg_class'::regclass
    AND d.objid = c.oid AND (d.deptype = 'e' OR c.relkind = 'S' AND d.deptype IN ('a', 'i'))) \gexec
SELECT format('ALTER ROUTINE %s OWNER TO noxxie_migrate', p.oid::regprocedure)
FROM pg_proc p
WHERE pronamespace = 'public'::regnamespace AND proowner <> 'noxxie_migrate'::regrole
  AND NOT EXISTS (SELECT FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass
    AND d.objid = p.oid AND d.deptype = 'e') \gexec
SELECT format('ALTER TYPE public.%I OWNER TO noxxie_migrate', typname)
FROM pg_type t
WHERE typnamespace = 'public'::regnamespace AND typtype IN ('e', 'd')
  AND typowner <> 'noxxie_migrate'::regrole
  AND NOT EXISTS (SELECT FROM pg_depend d WHERE d.classid = 'pg_type'::regclass
    AND d.objid = t.oid AND d.deptype = 'e') \gexec

GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO noxxie_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO noxxie_app;
-- E no que as próximas migrações criarem.
ALTER DEFAULT PRIVILEGES FOR ROLE noxxie_migrate IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO noxxie_app;
ALTER DEFAULT PRIVILEGES FOR ROLE noxxie_migrate IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO noxxie_app;
-- O histórico das migrações é só do dono.
SELECT 'REVOKE ALL ON public.seaql_migrations FROM noxxie_app'
WHERE to_regclass('public.seaql_migrations') IS NOT NULL \gexec

COMMIT;
