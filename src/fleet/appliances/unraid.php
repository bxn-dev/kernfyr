<?php
// Executed from stdin on Unraid. Only the small inventory below goes to stdout.
const SERVER = '/usr/local/emhttp/plugins/unRAIDServer';
const INSTALLED = '/var/log/plugins/unRAIDServer.plg';
const PLUGIN = '/usr/local/sbin/plugin';
const TASK_QUEUE = '/usr/local/emhttp/plugins/dynamix/include/TaskQueue.php';
const RELEASES = 'https://releases.unraid.net';

function fetchRelease(string $path, array $headers = []): string
{
    $curl = curl_init(RELEASES . $path);
    curl_setopt_array($curl, [
        CURLOPT_HTTPHEADER => $headers,
        CURLOPT_CONNECTTIMEOUT => 10,
        CURLOPT_TIMEOUT => 30,
        CURLOPT_FOLLOWLOCATION => false,
        CURLOPT_MAXFILESIZE => 1048576,
        CURLOPT_RETURNTRANSFER => true,
    ]);
    $data = curl_exec($curl);
    $code = curl_getinfo($curl, CURLINFO_RESPONSE_CODE);
    if ($code === 401 || $code === 403) exit(77);
    if (!$data || $code !== 200 || strlen($data) > 1048576) exit(1);
    return $data;
}

function flashVersion(): string
{
    $changes = file_get_contents('/boot/changes.txt', false, null, 0, 512);
    preg_match('/^# Version ([0-9.]+) /m', $changes, $match);
    return $match[1] ?? '';
}

function arrayReady(array $state): bool
{
    if (file_exists('/tmp/Patcher/patches.json')) {
        $patches = json_decode(file_get_contents('/tmp/Patcher/patches.json'), true);
        if (($patches['unraidVersion'] ?? null) !== $state['version']
            || ($patches['combinedVersion'] ?? null) !== $state['version']) return false;
    }
    return in_array($state['mdState'] ?? '', ['STARTED', 'STOPPED'], true)
        && ($state['mdNumDisabled'] ?? '') === '0'
        && ($state['mdNumMissing'] ?? '') === '0'
        && ($state['mdNumInvalid'] ?? '') === '0'
        && ($state['mdResync'] ?? '') === '0'
        && ($state['mdResyncPos'] ?? '') === '0'
        && ($state['safeMode'] ?? '') === 'no'
        && !file_exists('/usr/bin/plugin_update_helper');
}

function registeredKey(array $state): ?string
{
    $type = strtoupper($state['regTy'] ?? '');
    $key = realpath($state['regFILE'] ?? '');
    $expiry = $state['regExp'] ?? '';
    $trial = $state['regTm2'] ?? '';
    if (($state['regCheck'] ?? null) !== '' || empty($state['regGUID'])
        || !in_array($type, ['BASIC', 'PLUS', 'PRO', 'LIFETIME', 'STARTER', 'UNLEASHED', 'TRIAL'], true)
        || !$key || !preg_match('~^/boot/config/[^/]+\.key$~iD', $key) || !is_file($key) || !is_readable($key)
        || !filesize($key) || filesize($key) > 16384
        || ($type === 'TRIAL' && (!ctype_digit($trial) || (int)$trial <= time()))
        || (in_array($type, ['STARTER', 'UNLEASHED'], true) && !$expiry)
        || ($expiry && !ctype_digit($expiry))) return null;
    return $key;
}

function offer(array $state, array $info, string $key): array
{
    $current = $info['version'];
    if (!preg_match('/^7\.\d+\.\d+$/D', $current)
        || !is_link(INSTALLED)
        || trim(shell_exec(PLUGIN . ' category ' . INSTALLED) ?? '') !== 'stable'
        || trim(shell_exec(PLUGIN . ' version ' . INSTALLED) ?? '') !== $current) {
        return ['blocked' => true];
    }

    $query = ['branch' => 'stable', 'current_version' => $current];
    // A lapsed update period can still cover this particular release.
    $expiry = $state['regExp'] ?? '';
    if ($expiry) $query['update_exp'] = date('Y-m-d', (int)$expiry);
    $feed = json_decode(fetchRelease('/os?' . http_build_query($query)), true);
    $latest = $feed['version'] ?? '';
    if (!preg_match('/^7\.\d+\.\d+$/D', $latest) || ($feed['isEligible'] ?? null) !== true) {
        return ['blocked' => true];
    }
    if ($latest === $current && ($feed['isNewer'] ?? null) === false) return ['latest' => $latest];
    $sha = $feed['sha256'] ?? '';
    if (($feed['isNewer'] ?? null) !== true || !version_compare($latest, $current, '>')
        || !preg_match('/^[a-f0-9]{64}$/D', $sha)) exit(1);
    if (!is_readable(TASK_QUEUE) || !is_executable('/usr/bin/unshare') || !is_executable('/bin/mount')
        || !is_dir('/tmp/plugins') || is_link('/tmp/plugins')
        || !str_contains(file_get_contents(PLUGIN), '$file->SHA256')) {
        return ['blocked' => true, 'latest' => $latest];
    }
    $ignored = '/tmp/unraidcheck/ignored.json';
    if (file_exists($ignored)) {
        $versions = json_decode(file_get_contents($ignored), true)['updateOsIgnoredReleases'] ?? null;
        if (!is_array($versions) || in_array($latest, $versions, true)) return ['blocked' => true];
    }

    // Same license-bound lookup as Tools > Update OS. Never forward the header to a CDN.
    $license = file_get_contents($key);
    if (!$license) exit(77);
    $token = rtrim(strtr(base64_encode($license), '+/', '-_'), '=');
    $release = json_decode(fetchRelease('/sha256/' . $sha, ['X-Unraid-Keyfile: ' . $token]), true);
    $plugin = $release['plugin_sha256'] ?? '';
    $url = $release['plugin_url'] ?? '';
    $prefix = RELEASES . '/dl/stable/' . $latest . '/';
    if (($release['version'] ?? null) !== $latest || ($release['sha256'] ?? null) !== $sha
        || ($release['published'] ?? null) !== true || ($release['branch'] ?? null) !== 'stable'
        || !preg_match('/^[a-f0-9]{64}$/D', $plugin) || !str_starts_with($url, $prefix)
        || !preg_match('~^[a-f0-9]{64}/unRAIDServer\.plg$~D', substr($url, strlen($prefix)))) exit(1);
    $plan = hash('sha256', implode("\n", [$info['uuid'], $info['boot'], $current, $latest, $sha, $plugin]));
    return ['latest' => $latest, 'release' => $plan, 'path' => substr($url, strlen(RELEASES)),
        'sha' => $plugin, 'archive' => $sha];
}

function guardedManifest(string $manifest, string $current, string $sha): ?string
{
    if (!preg_match('/^7\.\d+\.\d+$/D', $current) || !preg_match('/^[a-f0-9]{64}$/D', $sha)) return null;
    // Have the plugin manager verify the very ZIP it will extract, in
    // addition to Unraid's own MD5 and flash checks. Reject template changes.
    $zip = '<FILE Name="/tmp/&name;.zip">' . "\n" . '<URL>&zip;</URL>';
    $manifest = str_replace($zip . "\n</FILE>",
        $zip . "\n<SHA256>$sha</SHA256>\n</FILE>", $manifest, $count);
    if ($count !== 1) return null;

    // Check inside the native updater, after its lock (where supported)
    // and again after the download. Never modify the rollback script.
    $start = '<FILE Name="/tmp/&name;.sh" Run="/bin/bash">' . "\n<INLINE>\nrm /tmp/&name;.sh\n";
    $guard = 'test "$(' . PLUGIN . ' version ' . INSTALLED . ')" = ' . $current . " || exit 1\n"
        . "head -n 1 /boot/changes.txt | grep -Fq '# Version $current ' || exit 1\n"
        . "grep -Fq '**REBOOT REQUIRED!**' " . SERVER . "/README.md\ntest \$? = 1 || exit 1\n";
    $manifest = str_replace($start, $start . $guard, $manifest, $count);
    return $count === 2 ? $manifest : null;
}

function pluginsIdle(array $tasks): bool
{
    foreach ($tasks as $task) {
        if (($task['type'] ?? null) === 'plugins'
            && !in_array($task['status'] ?? null, ['done', 'error'], true)) return false;
    }
    return true;
}

// Unraid 7.4.0/1 serialize WebGUI launches in TaskQueue, not in plugin.
function lockPluginQueue()
{
    $docroot = '/usr/local/emhttp';
    require_once TASK_QUEUE;
    if (!function_exists('task_type_lock') || !function_exists('task_list')) exit(1);
    $queue = task_type_lock('plugins');
    if (!$queue || !pluginsIdle(task_list())
        || file_exists('/tmp/plugins/pluginPending/unRAIDServer.plg')
        || file_exists('/tmp/plugins/pluginPending/unRAIDServer-.plg')) exit(1);
    return $queue;
}

function installRelease(array $candidate, string $current): void
{
    $manifest = fetchRelease($candidate['path']);
    if (hash('sha256', $manifest) !== $candidate['sha']) exit(1);
    $manifest = guardedManifest($manifest, $current, $candidate['archive']);
    if ($manifest === null) exit(1);

    // Keep the lock alive through the final checks and reboot request.
    $queue = lockPluginQueue();
    $dir = '/tmp/kernfyr-' . bin2hex(random_bytes(16));
    if (!mkdir($dir, 0700)) exit(1);
    $file = $dir . '/unRAIDServer.plg';
    try {
        if (file_put_contents($file, $manifest) !== strlen($manifest)
            || trim(shell_exec(PLUGIN . " version $file") ?? '') !== $candidate['latest']
            || trim(shell_exec(PLUGIN . " category $file") ?? '') !== 'stable'
            || trim(shell_exec(PLUGIN . ' version ' . INSTALLED) ?? '') !== $current
            || flashVersion() !== $current || !arrayReady(parse_ini_file('/var/local/emhttp/var.ini'))) {
            throw new RuntimeException();
        }
        // Use the native update path: "install" treats .10 as older than .9.
        // Give only this process the verified manifest at its fixed cache path.
        exec("/usr/bin/unshare --mount --propagation private /bin/sh -c "
            . "'/bin/mount --bind $dir /tmp/plugins && exec " . PLUGIN . " update unRAIDServer.plg' 2>&1",
            $lines, $code);
    } finally {
        if (file_exists($file)) unlink($file);
        if (is_dir("$dir/pluginPending")) rmdir("$dir/pluginPending");
        rmdir($dir);
    }
    clearstatcache(true);
    $log = implode("\n", $lines);
    // Even a nonzero exit can follow a partial write to the boot device.
    if ($code !== 0 || !str_contains($log, 'Update successful - PLEASE REBOOT YOUR SERVER')
        || str_contains($log, 'Third party plugins found')
        || !str_contains(file_get_contents(SERVER . '/README.md'), '**REBOOT REQUIRED!**')
        || trim(shell_exec(PLUGIN . ' version ' . INSTALLED) ?? '') !== $candidate['latest']
        || flashVersion() !== $candidate['latest']
        || !arrayReady(parse_ini_file('/var/local/emhttp/var.ini'))) exit(2);
    exec('/sbin/reboot', $output, $status);
    exit($status === 0 ? 0 : 2);
}

$action = $argv[1] ?? '';
if (!in_array($action, ['probe', 'scan', 'install'], true)) return;
ini_set('display_errors', '0');
ini_set('log_errors', '0');
umask(0077);
if (trim(shell_exec('id -u') ?? '') !== '0') exit(77);
$lock = fopen('/var/run/kernfyr-os.lock', 'c');
if (!$lock || !flock($lock, LOCK_EX | LOCK_NB)) exit(75);
$state = @parse_ini_file('/var/local/emhttp/var.ini');
$version = parse_ini_file('/etc/unraid-version')['version'] ?? '';
if (!$version || ($state['version'] ?? '') !== $version || empty($state['mdState'])) exit(75);
$key = registeredKey($state);
$info = [
    'uuid' => trim(file_get_contents('/sys/class/dmi/id/product_uuid')),
    'boot' => trim(file_get_contents('/proc/sys/kernel/random/boot_id')),
    'version' => $version,
    'blocked' => !$key || !arrayReady($state) || flashVersion() !== $version
        || str_contains(file_get_contents(SERVER . '/README.md'), '**REBOOT REQUIRED!**'),
];
if (!$info['blocked'] && in_array($action, ['scan', 'install'], true)) {
    $candidate = offer($state, $info, $key);
    if ($action === 'install') {
        if (!isset($candidate['release']) || $candidate['release'] !== ($argv[2] ?? null)) exit(1);
        installRelease($candidate, $version);
    }
    unset($candidate['path'], $candidate['sha'], $candidate['archive']);
    $info = $candidate + $info;
}
if ($action === 'install') exit(1);
echo json_encode($info);
