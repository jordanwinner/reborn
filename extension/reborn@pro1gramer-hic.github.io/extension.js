// SPDX-License-Identifier: GPL-3.0-or-later
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const NAME = 'org.reborn.Shell';
const PATH = '/org/reborn/Shell';
const SETTLE_MS = 250;
const INTERFACE = `<node>
  <interface name="org.reborn.Shell">
    <method name="Windows"><arg type="s" direction="out" name="windows"/></method>
    <method name="Monitors"><arg type="s" direction="out" name="monitors"/></method>
    <method name="Place">
      <arg type="s" direction="in" name="placement"/>
      <arg type="b" direction="out" name="placed"/>
    </method>
    <method name="Watch"/>
  </interface>
</node>`;

const isMaximized = window => typeof window.is_maximized === 'function'
    ? window.is_maximized()
    : window.get_maximized() === Meta.MaximizeFlags.BOTH;

function setMaximized(window, maximized) {
    if (typeof window.is_maximized === 'function') {
        if (maximized)
            window.maximize();
        else
            window.unmaximize();
    } else if (maximized) {
        window.maximize(Meta.MaximizeFlags.BOTH);
    } else {
        window.unmaximize(Meta.MaximizeFlags.BOTH);
    }
}

const normalWindows = () => global.get_window_actors()
    .map(actor => actor.meta_window)
    .filter(window => window.get_window_type() === Meta.WindowType.NORMAL &&
        !window.is_skip_taskbar());

function describe(window) {
    const frame = window.get_frame_rect();
    const client = window.frame_rect_to_client_rect(frame);
    return {
        id: Number(window.get_id()),
        class: window.get_wm_class() ?? '',
        instance: window.get_wm_class_instance() ?? '',
        title: window.get_title() ?? '',
        pid: window.get_pid(),
        desktop: window.is_on_all_workspaces() ? -1 : window.get_workspace().index(),
        x: frame.x,
        y: frame.y,
        width: client.width,
        height: client.height,
        maximized: isMaximized(window),
    };
}

function place(window, target) {
    if (target.desktop >= 0) {
        const workspaces = global.workspace_manager;
        while (workspaces.get_n_workspaces() <= target.desktop)
            workspaces.append_new_workspace(false, global.get_current_time());
        window.change_workspace_by_index(target.desktop, false);
    }
    setMaximized(window, false);
    const frame = window.client_rect_to_frame_rect(new Mtk.Rectangle({
        x: target.x, y: target.y, width: target.width, height: target.height,
    }));
    window.move_resize_frame(false, target.x, target.y, frame.width, frame.height);
    if (target.maximized)
        setMaximized(window, true);
}

export default class RebornExtension extends Extension {
    enable() {
        this._watchers = new Map();
        this._signals = [];
        this._settling = 0;
        // Windows Mutter has not shown yet, with the place asked for each: Mutter gives a
        // window its first place when it shows it, over any place given before.
        this._unshown = new Map();
        this._dbus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._dbus.export(Gio.DBus.session, PATH);
        this._owner = Gio.bus_own_name_on_connection(Gio.DBus.session, NAME,
            Gio.BusNameOwnerFlags.NONE, null, null);
        this._connect(global.display, 'window-created', (_display, window) => {
            this._unshown.set(window, null);
            this._follow(window);
            this._changed();
        });
        this._connect(global.workspace_manager, 'workspace-added', () => this._changed());
        this._connect(global.workspace_manager, 'workspace-removed', () => this._changed());
        this._connect(Main.layoutManager, 'monitors-changed', () => this._changed());
        normalWindows().forEach(window => this._follow(window));
    }

    disable() {
        for (const [object, id] of this._signals)
            object.disconnect(id);
        for (const id of this._watchers.values())
            Gio.bus_unwatch_name(id);
        if (this._settling)
            GLib.source_remove(this._settling);
        Gio.bus_unown_name(this._owner);
        this._dbus.unexport();
        this._watchers = null;
        this._signals = null;
        this._unshown = null;
        this._settling = 0;
        this._dbus = null;
    }

    Windows() {
        return JSON.stringify(normalWindows().map(describe));
    }

    MonitorsAsync(_params, invocation) {
        Gio.DBus.session.call('org.gnome.Mutter.DisplayConfig', '/org/gnome/Mutter/DisplayConfig',
            'org.gnome.Mutter.DisplayConfig', 'GetCurrentState', null, null,
            Gio.DBusCallFlags.NONE, -1, null, (connection, result) => {
                const connectors = new Map();
                try {
                    const [, , logical] = connection.call_finish(result).deepUnpack();
                    for (const [x, y, , , , monitors] of logical) {
                        if (monitors.length > 0)
                            connectors.set(`${x},${y}`, monitors[0][0]);
                    }
                } catch (e) {
                    logError(e, 'reborn: monitor names');
                }
                const display = global.display;
                const monitors = [];
                for (let i = 0; i < display.get_n_monitors(); i++) {
                    const area = display.get_monitor_geometry(i);
                    monitors.push({
                        name: connectors.get(`${area.x},${area.y}`) ?? `monitor-${i}`,
                        x: area.x,
                        y: area.y,
                        width: area.width,
                        height: area.height,
                        primary: i === display.get_primary_monitor(),
                    });
                }
                invocation.return_value(new GLib.Variant('(s)', [JSON.stringify(monitors)]));
            });
    }

    Place(placement) {
        const target = JSON.parse(placement);
        const window = normalWindows().find(w => Number(w.get_id()) === target.id);
        if (!window)
            return false;
        if (this._unshown.has(window))
            this._unshown.set(window, target);
        else
            place(window, target);
        return true;
    }

    WatchAsync(_params, invocation) {
        const watcher = invocation.get_sender();
        if (!this._watchers.has(watcher)) {
            this._watchers.set(watcher, Gio.bus_watch_name_on_connection(Gio.DBus.session,
                watcher, Gio.BusNameWatcherFlags.NONE, null, () => {
                    Gio.bus_unwatch_name(this._watchers.get(watcher));
                    this._watchers.delete(watcher);
                }));
        }
        invocation.return_value(null);
    }

    _connect(object, signal, callback) {
        this._signals.push([object, object.connect(signal, callback)]);
    }

    _follow(window) {
        const changed = () => this._changed();
        const signals = ['position-changed', 'size-changed', 'workspace-changed', 'notify::title']
            .map(signal => [window, window.connect(signal, changed)]);
        signals.push([window, window.connect('shown', () => {
            const target = this._unshown.get(window);
            this._unshown.delete(window);
            if (target)
                place(window, target);
        })]);
        signals.push([window, window.connect('unmanaged', () => {
            this._unshown.delete(window);
            for (const [object, id] of signals)
                object.disconnect(id);
            this._signals = this._signals.filter(entry => !signals.includes(entry));
            this._changed();
        })]);
        this._signals.push(...signals);
    }

    _changed() {
        if (this._settling)
            return;
        this._settling = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SETTLE_MS, () => {
            this._settling = 0;
            for (const watcher of this._watchers.keys()) {
                Gio.DBus.session.call(watcher, '/reborn', 'org.reborn.Reborn', 'changed', null,
                    null, Gio.DBusCallFlags.NONE, -1, null, null);
            }
            return GLib.SOURCE_REMOVE;
        });
    }
}
