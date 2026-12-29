# The first start

Some things cannot start until you have given them something: a password for a proxy, a setting an extension asks for, the
password of a secret store, a sign-in. When {{ name }} finds one, it asks, the way a new computer asks when you first sign in,
instead of failing later with a message about something else.

## On a new home

The first time {{ name }} runs with no {{ config_file }} of your own, and something is waiting for you, a screen opens before the
window. It has a page for each thing that asks ({{ name }} itself, then each extension), a bar that says where you are, and each
question as its own field:

- a **password or a key** is typed in a field that shows dots, goes to the host's secret store and nowhere else, and is gone from
  the screen once it is kept;
- a **setting** is a form the extension described, as Settings draws it;
- a **locked secret store** has an **Unlock** button that opens the dialog Secrets uses;
- an **account** that needs you has a **Sign in** button that opens the dialog Accounts uses.

**Leave it** sets a question aside (what depends on it stays stopped, and says so). A question that something cannot run without
has no such button, but **Set up later** closes the screen whatever is left; the same questions wait for you on the page below.
When everything is answered or set aside, the first start is over and {{ name }} writes `[setup] done = true` to
{{ config_file }}, so it does not ask again.

!!! example "Worked example: a proxy that needs its upstream password"
    1. Install the local proxy extension and, in {{ config_file }}, give it the upstream proxy and the name of a secret:

        ```toml
        [ext.proxy]
        enabled = true
        upstream = "corp.example:8080"
        upstream_user = "svc"
        upstream_password_secret = "corp_pw"
        ```

    2. Start {{ name }}. The first-start screen shows **The upstream proxy's password**, with the line "Keeps daemon:proxy/proxy
       stopped until it is done."
    3. Type the password and press **Save**. The proxy starts by itself, and programs the host starts afterwards use it.

## Later

When something needs you after the first start (an extension you added, a store that locked, a secret someone removed), a banner
at the top of the home page says how many things wait, and **Review** opens **Setup needed**: the same questions, and a list of
what is stopped until then and why. **Settings, About** has a **Setup** row with the same count and an **Open** button.

## From a terminal

`{{ program }} setup` lists what waits and ends with status 1 while something that cannot run without it is missing:

```text
setup: needed
needed  proxy.upstream_password  The upstream proxy's password (keeps daemon:proxy/proxy stopped)
stopped daemon:proxy/proxy: it needs The upstream proxy's password
```

`{{ program }} setup proxy.upstream_password` asks for the value (a password is typed with no echo, or read as one line of standard
input, never from the command line); `{{ program }} setup proxy.area --input value=north` gives a value that is not secret;
`{{ program }} setup --skip proxy.area` sets a need aside. `{{ program }} setup --format json` prints the whole state. A host that is running
reads it again as soon as it is told (a secret put, an account signed in) and starts what was waiting.

A host with no screen (`{{ program }} serve`, a portal's host) logs each need once and, while one is unmet, prints `{"setup": {"phase": ..., "unmet": [...]}}`
after it has said it is ready; whatever waits stays stopped, and everything else serves as usual. The web app of a host answers the
same questions as the window does.

## Who may answer

The window you use on your own computer may answer. So may the page of the host's own web server, once you have accepted its key.
Any other key sees only that something is waiting and what it is called: it cannot read what is asked or give a value.
