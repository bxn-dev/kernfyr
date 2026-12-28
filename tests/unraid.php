<?php
require __DIR__ . '/../src/fleet/appliances/unraid.php';

foreach (['running', 'queued', 'aborting', 'unknown', null] as $status) {
    if (pluginsIdle([['type' => 'plugins', 'status' => $status]])) {
        throw new Exception('Concurrent plugin launch accepted');
    }
}
if (!pluginsIdle([['type' => 'plugins', 'status' => 'done'], ['type' => 'docker', 'status' => 'running']])) {
    throw new Exception('An unrelated task blocked the plugin queue');
}

// A synthetic plugin; no device access or vendor scripts.
$step = <<<'XML'
<FILE Name="/tmp/&name;.sh" Run="/bin/bash">
<INLINE>
rm /tmp/&name;.sh
exit 0
</INLINE>
</FILE>
XML;
$zip = <<<'XML'
<FILE Name="/tmp/&name;.zip">
<URL>&zip;</URL>
</FILE>
XML;
$rollback = str_replace('Run="/bin/bash"', 'Run="/bin/bash" Method="remove"', $step);
$template = "<PLUGIN>$step$zip$step$rollback</PLUGIN>";
$sha = str_repeat('a', 64);
foreach ([$step . $zip, $step . $step, $template . $zip] as $changed) {
    if (guardedManifest($changed, '7.4.9', $sha) !== null) throw new Exception('Unexpected template accepted');
}
$manifest = guardedManifest($template, '7.4.9', $sha);
$xml = simplexml_load_string(strtr($manifest, ['&name;' => 'fixture', '&zip;' => 'archive']), null, LIBXML_NONET);
if (!$xml || (string)$xml->FILE[1]->SHA256 !== $sha || !str_contains($manifest, $rollback)) {
    throw new Exception('Invalid ZIP verification or modified rollback');
}
foreach ([0, 2] as $index) {
    $script = strtr((string)$xml->FILE[$index]->INLINE, [
        'rm /tmp/fixture.sh' => ':',
        PLUGIN . ' version ' . INSTALLED => 'echo "$1"',
        '/boot/changes.txt' => '<<< "# Version $2 date"',
        SERVER . '/README.md' => '<<< "$3"',
    ]);
    foreach (['7.4.9 7.4.9 ok' => 0, '7.4.10 7.4.9 ok' => 1, '7.4.9 7.4.10 ok' => 1,
        "7.4.9 7.4.9 '**REBOOT REQUIRED!**'" => 1] as $args => $expected) {
        exec('bash -c ' . escapeshellarg($script) . " test $args", $output, $status);
        if ($status !== $expected) throw new Exception("Unsafe transition at step $index: $args");
    }
}
