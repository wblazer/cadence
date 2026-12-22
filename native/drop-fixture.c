#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static Display *d;
static Window src, dst;
static Atom a(const char *name) { return XInternAtom(d, name, False); }
static void send_msg(const char *type, long x, long y, long z, long w) {
    XEvent out = {0};
    out.xclient.type=ClientMessage;
    out.xclient.window=dst;
    out.xclient.display=d;
    out.xclient.message_type=a(type);
    out.xclient.format=32;
    out.xclient.data.l[0]=src;
    out.xclient.data.l[1]=x;
    out.xclient.data.l[2]=y;
    out.xclient.data.l[3]=z;
    out.xclient.data.l[4]=w;
    XSendEvent(d, dst, False, NoEventMask, &out);
    XFlush(d);
}

int main(int argc,char **argv) {
    const char *home=getenv("XDG_RUNTIME_DIR");
    const char *authority=getenv("XAUTHORITY");
    const char *display=getenv("DISPLAY");
    if (argc!=3 || !home || !authority || !display || !strstr(home, "/cad-session-")
        || display[0]!=':' || atoi(display+1)<5000 || strncmp(authority,home,strlen(home))
        || strcmp(authority+strlen(home),"/authority") || strncmp(argv[2],"file://",7)) return 7;
    alarm(5);
    d=XOpenDisplay(NULL);
    if(!d) return 8;
    src=XCreateSimpleWindow(d, DefaultRootWindow(d), 1900,1100,4,4,0,0,0);
    dst=strtoul(argv[1],NULL,10);
    Atom sel=a("XdndSelection"), uri=a("text/uri-list");
    XSetSelectionOwner(d,sel,src,CurrentTime);
    XSync(d,False);
    if (XGetSelectionOwner(d,sel)!=src) return 9;
    send_msg("XdndEnter",5L<<24,uri,0,0);
    send_msg("XdndPosition",0,(458<<16)|225,CurrentTime,a("XdndActionCopy"));
    int dropped=0;
    for (;;) {
        XEvent ev;
        XNextEvent(d,&ev);
        if (ev.type==SelectionRequest) {
            XSelectionRequestEvent *req=&ev.xselectionrequest;
            if(req->target!=uri || req->selection!=sel) return 10;
            XChangeProperty(d,req->requestor,req->property,req->target,8,PropModeReplace,(unsigned char*)argv[2],strlen(argv[2]));
            XEvent response={0};
            response.xselection.type=SelectionNotify;
            response.xselection.requestor=req->requestor;
            response.xselection.selection=sel;
            response.xselection.target=uri;
            response.xselection.property=req->property;
            response.xselection.time=req->time;
            XSendEvent(d,req->requestor,False,NoEventMask,&response);
            XFlush(d);
        } else if(ev.type==ClientMessage && ev.xclient.message_type==a("XdndStatus") && !dropped) {
            if (!(ev.xclient.data.l[1]&1)) return 11;
            dropped=1;
            send_msg("XdndDrop",0,CurrentTime,0,0);
        } else if(ev.type==ClientMessage && ev.xclient.message_type==a("XdndFinished")) {
            XCloseDisplay(d);
            return !(ev.xclient.data.l[1]&1);
        }
    }
}
