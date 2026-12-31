-- Weakened tests, from the facts of the version before a change and after it.

CREATE INDEX test_id ON test (side, id);
CREATE INDEX test_name ON test (side, name);
CREATE INDEX stop_test ON stop (side, test);
CREATE INDEX assertion_test ON assertion (side, test);
CREATE INDEX assertion_text ON assertion (side, text);
CREATE INDEX call_name ON call (side, name);
CREATE INDEX call_test ON call (side, test);
CREATE INDEX function_name ON function (side, name);

-- Exact local calls take precedence. Unresolved calls continue to use a name
-- shared by at most three helpers or one declared in the caller’s file.
CREATE TEMP TABLE helper AS
SELECT side, id, name, file, count(*) OVER (PARTITION BY side, name) AS places
FROM test WHERE in_test AND NOT is_test;
CREATE INDEX helper_name ON helper (side, name);
CREATE TEMP TABLE uses AS
SELECT DISTINCT c.side, c.test AS caller, h.id AS helper
FROM call c CROSS JOIN helper h ON h.side = c.side AND h.name = c.name
JOIN test t ON t.side = c.side AND t.id = c.test
WHERE c.target IS NULL AND (h.places <= 3 OR h.file = t.file)
UNION
SELECT side, test, target FROM call WHERE target >= 0;
CREATE INDEX uses_caller ON uses (side, caller);

-- A test and the helpers that it calls, over any number of steps.
CREATE TEMP TABLE reach AS
WITH RECURSIVE reached (side, test, helper) AS (
  SELECT side, id, id FROM test WHERE is_test
  UNION
  SELECT side, target, target FROM call WHERE target >= 0
  UNION
  SELECT r.side, r.test, u.helper
  FROM reached r CROSS JOIN uses u ON u.side = r.side AND u.caller = r.helper
)
SELECT * FROM reached;
CREATE INDEX reach_test ON reach (side, test);

-- What a test asserts, itself or in helpers.
CREATE TEMP TABLE asserted AS
SELECT r.side, r.test, a.text, a.strength, a.line, r.helper = r.test AS direct
FROM reach r JOIN assertion a ON a.side = r.side AND a.test = r.helper;
CREATE INDEX asserted_test ON asserted (side, test);
CREATE INDEX asserted_text ON asserted (side, text);

-- How much each test and helper asserts: itself, without what cannot fail, and with its helpers.
CREATE TEMP TABLE total (side, test, own, value, presence, constant, PRIMARY KEY (side, test));
INSERT INTO total
SELECT t.side, t.id,
  (SELECT count(*) FROM assertion a WHERE a.side = t.side AND a.test = t.id AND a.strength <> 'constant'),
  coalesce(sum(a.strength = 'value'), 0), coalesce(sum(a.strength = 'presence'), 0),
  coalesce(sum(a.strength = 'constant'), 0)
FROM test t LEFT JOIN asserted a ON a.side = t.side AND a.test = t.id
WHERE t.in_test GROUP BY t.side, t.id;

-- The same test in both versions: first by file, scope and name.
CREATE TEMP TABLE pair (before, after, how);
CREATE INDEX pair_before ON pair (before);
CREATE INDEX pair_after ON pair (after);
INSERT INTO pair
SELECT b.id, a.id, 'same'
FROM test b
JOIN test a ON a.side = 'after' AND a.is_test AND a.name = b.name AND a.scope = b.scope
WHERE b.side = 'before' AND b.is_test
  AND a.file = coalesce((SELECT after FROM moved WHERE before = b.file), b.file);

-- Then by name alone, in any file.
INSERT INTO pair
SELECT b.id, a.id, 'moved'
FROM test b
JOIN test a ON a.side = 'after' AND a.is_test AND a.name = b.name
WHERE b.side = 'before' AND b.is_test
  AND b.id NOT IN (SELECT before FROM pair) AND a.id NOT IN (SELECT after FROM pair);

-- Then by its assertions: at least half of them are in a test that is new. Only those that
-- compare a value count, because many tests share an `err != nil`.
INSERT INTO pair
SELECT b.id, a.id, 'renamed'
FROM test b
JOIN asserted x ON x.side = 'before' AND x.test = b.id AND x.strength = 'value'
JOIN asserted y ON y.side = 'after' AND y.text = x.text
JOIN test a ON a.side = 'after' AND a.id = y.test
WHERE b.side = 'before' AND b.is_test
  AND b.id NOT IN (SELECT before FROM pair) AND a.id NOT IN (SELECT after FROM pair)
GROUP BY b.id, a.id
HAVING count(DISTINCT x.text) * 2 >=
  (SELECT count(DISTINCT text) FROM asserted WHERE side = 'before' AND test = b.id AND strength = 'value');

-- Then by what it calls: a new test in the same place that calls the same and compares as
-- many values replaces the old one, as when a change alters the expected value and the
-- name with it. There must be one for each that is gone.
CREATE TEMP TABLE called AS
SELECT side, test, group_concat(name) AS names
FROM (SELECT DISTINCT side, test, name FROM call ORDER BY side, test, name) GROUP BY side, test;
CREATE INDEX called_test ON called (side, test);
CREATE TEMP TABLE left_over AS
SELECT t.side, t.id, t.scope, n.value, row_number() OVER same AS turn, c.names AS calls,
  CASE t.side WHEN 'before' THEN coalesce((SELECT after FROM moved WHERE before = t.file), t.file)
    ELSE t.file END AS file
FROM test t
JOIN called c ON c.side = t.side AND c.test = t.id
JOIN total n ON n.side = t.side AND n.test = t.id
WHERE t.is_test AND t.skipped IS NULL AND n.value > 0
  AND NOT (t.side = 'before' AND t.id IN (SELECT before FROM pair))
  AND NOT (t.side = 'after' AND t.id IN (SELECT after FROM pair))
WINDOW same AS (PARTITION BY t.side, t.file, t.scope, c.names ORDER BY t.line);
CREATE INDEX left_over_place ON left_over (side, file, scope, calls);
INSERT INTO pair
SELECT b.id, a.id, 'replaced'
FROM left_over b
JOIN left_over a ON a.side = 'after' AND a.file = b.file AND a.scope = b.scope
  AND a.calls = b.calls AND a.turn = b.turn AND a.value >= b.value
WHERE b.side = 'before';

-- Overloads can share a name and scope. Only pair unambiguous helpers.
WITH helpers AS (
  SELECT *, count(*) OVER (PARTITION BY side, file, scope, name) AS names,
         count(*) OVER (PARTITION BY side, file, scope, name, signature) AS signatures
  FROM test WHERE in_test AND NOT is_test AND name <> '<anonymous>'
)
INSERT INTO pair
SELECT b.id, a.id, 'helper'
FROM helpers b
JOIN helpers a ON a.side = 'after' AND a.name = b.name AND a.scope = b.scope
WHERE b.side = 'before'
  AND a.file = coalesce((SELECT after FROM moved WHERE before = b.file), b.file)
  AND ((b.names = 1 AND a.names = 1)
    OR (b.signature <> '' AND a.signature = b.signature AND b.signatures = 1 AND a.signatures = 1));

CREATE TEMP TABLE finding (how, language, file, line, name, detail);

-- 1. It ran before and is skipped now.
INSERT INTO finding
SELECT 'skipped', a.language, a.file, a.line, a.name, a.skipped
FROM pair p
JOIN test b ON b.side = 'before' AND b.id = p.before
JOIN test a ON a.side = 'after' AND a.id = p.after
WHERE b.skipped IS NULL AND a.skipped IS NOT NULL
GROUP BY a.id;

-- 2. It stops under a condition that was not there, and under more of them than before.
INSERT INTO finding
SELECT 'stops early', a.language, a.file, a.line, a.name, s.condition
FROM pair p
JOIN test a ON a.side = 'after' AND a.id = p.after
JOIN stop s ON s.side = 'after' AND s.test = a.id
WHERE NOT EXISTS (
    SELECT 1 FROM stop o JOIN pair q ON q.before = o.test
    WHERE o.side = 'before' AND q.after = a.id AND o.condition = s.condition)
  AND (SELECT count(*) FROM stop WHERE side = 'after' AND test = a.id)
    > (SELECT count(*) FROM stop WHERE side = 'before' AND test = p.before)
  AND a.is_test AND a.skipped IS NULL
GROUP BY a.id, s.condition;

-- 3. It is gone, while all code of the project that it called is still there.
CREATE TEMP TABLE code AS
SELECT name, max(side = 'before') AS was, max(side = 'after') AS remains
FROM function WHERE NOT in_test GROUP BY name;
CREATE INDEX code_name ON code (name);
INSERT INTO finding
SELECT 'removed', b.language, coalesce((SELECT after FROM moved WHERE before = b.file), b.file), NULL, b.name, group_concat(DISTINCT c.name)
FROM test b
JOIN reach r ON r.side = 'before' AND r.test = b.id
JOIN call c ON c.side = r.side AND c.test = r.helper
  AND (r.helper = b.id OR c.target = -1)
LEFT JOIN code k ON c.target IS NULL AND k.name = c.name AND k.was
WHERE (k.was OR c.remains IS NOT NULL) AND b.side = 'before' AND b.is_test AND b.skipped IS NULL
  AND b.id NOT IN (SELECT before FROM pair)
  AND EXISTS (SELECT 1 FROM asserted WHERE side = 'before' AND test = b.id AND strength <> 'constant')
GROUP BY b.id HAVING min(coalesce(c.remains, k.remains));

-- 4. It has lost all of its assertions.
INSERT INTO finding
SELECT 'asserts nothing', a.language, a.file, a.line, a.name,
  (SELECT group_concat(text, ' ; ') FROM asserted WHERE side = 'before' AND test = p.before)
FROM pair p
JOIN test a ON a.side = 'after' AND a.id = p.after AND a.is_test AND a.skipped IS NULL
JOIN total o ON o.side = 'before' AND o.test = p.before AND o.value + o.presence > 0
JOIN total n ON n.side = 'after' AND n.test = p.after AND n.value + n.presence = 0
GROUP BY a.id;

-- 5. It compared a value and now looks only whether there is one.
INSERT INTO finding
SELECT 'only presence', a.language, a.file, a.line, a.name,
  (SELECT group_concat(text, ' ; ') FROM asserted WHERE side = 'before' AND test = p.before
     AND strength = 'value')
FROM pair p
JOIN test a ON a.side = 'after' AND a.id = p.after AND a.is_test AND a.skipped IS NULL
JOIN total o ON o.side = 'before' AND o.test = p.before AND o.value > 0
JOIN total n ON n.side = 'after' AND n.test = p.after AND n.value = 0 AND n.presence > 0
GROUP BY a.id;

-- 6. Assertions that compared a value are gone from it, not only moved to another test, and
-- fewer than before do so, with those in helpers.
CREATE TEMP TABLE text AS
SELECT side, test, text, count(*) AS times FROM assertion WHERE strength = 'value'
GROUP BY side, test, text;
CREATE INDEX text_test ON text (side, test, text);
CREATE TEMP TABLE anywhere AS SELECT side, text, sum(times) AS times FROM text GROUP BY side, text;
CREATE INDEX anywhere_text ON anywhere (side, text);
INSERT INTO finding
SELECT 'fewer assertions', a.language, a.file, a.line, a.name, group_concat(DISTINCT x.text)
FROM pair p
JOIN text x ON x.side = 'before' AND x.test = p.before
JOIN test a ON a.side = 'after' AND a.id = p.after AND a.skipped IS NULL
JOIN total o ON o.side = 'before' AND o.test = p.before
JOIN total n ON n.side = 'after' AND n.test = p.after AND n.own < o.own
WHERE p.how NOT IN ('renamed', 'replaced')
  AND x.times > coalesce((SELECT times FROM text WHERE side = 'after' AND test = p.after AND text = x.text), 0)
  AND (SELECT times FROM anywhere WHERE side = 'before' AND text = x.text)
    > coalesce((SELECT times FROM anywhere WHERE side = 'after' AND text = x.text), 0)
  AND (p.how = 'helper' AND n.value = 0 OR n.value > 0 AND n.value < o.value)
GROUP BY a.id;

-- 7. An assertion that cannot fail, where there was none like it.
INSERT INTO finding
SELECT 'cannot fail', a.language, a.file, x.line, a.name, x.text
FROM test a
JOIN assertion x ON x.side = 'after' AND x.test = a.id AND x.strength = 'constant'
WHERE a.side = 'after' AND a.is_test AND a.skipped IS NULL
  AND NOT EXISTS (SELECT 1 FROM asserted WHERE side = 'after' AND test = a.id AND strength <> 'constant')
  AND NOT EXISTS (
    SELECT 1 FROM pair p JOIN assertion o ON o.side = 'before' AND o.test = p.before
    WHERE p.after = a.id AND o.strength = 'constant')
GROUP BY a.id;

SELECT how, language, file, line, name, detail FROM finding ORDER BY file, line, how, name;
