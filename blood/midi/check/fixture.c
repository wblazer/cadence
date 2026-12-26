#include <alsa/asoundlib.h>
#include <fcntl.h>
#include <poll.h>
#include <sys/stat.h>
#include <unistd.h>
#include <time.h>

struct _snd_seq {
    int fd;
    snd_seq_event_t event;
};
static int state(void) {
    FILE *f = fopen(getenv("FIXTURE_STATE"), "r");
    if (!f) return 'X';
    int ch = getc(f);
    fclose(f);
    return ch;
}
static void trace(const char *op, int id) {
    FILE *f = fopen(getenv("FIXTURE_CALLS"), "a");
    if (!f) abort();
    fprintf(f,"%s %d\n",op,id);
    fclose(f);
}
int snd_seq_open(snd_seq_t **out, const char *name, int streams, int mode) {
    trace("new",0);
    if (state()=='X') return -EACCES;
    *out = calloc(1,sizeof(snd_seq_t));
    (*out)->fd = -1;
    return 0;
}
int snd_seq_close(snd_seq_t *s) {
    trace("close",0);
    if (s->fd>=0) close(s->fd);
    free(s);
    return 0;
}
int snd_seq_set_client_name(snd_seq_t *s, const char *n) {return 0;}
int snd_seq_client_id(snd_seq_t *s) {return 88;}
int snd_seq_drain_output(snd_seq_t *s) {return 0;}
int snd_seq_alloc_named_queue(snd_seq_t *s, const char *n) {return 1;}
int snd_seq_free_queue(snd_seq_t *s, int q) {return 0;}
int snd_seq_control_queue(snd_seq_t *s,int q,int type,int v,snd_seq_event_t *e){return 0;}
int snd_seq_set_queue_tempo(snd_seq_t *s,int q,snd_seq_queue_tempo_t *t){return 0;}
int snd_seq_get_any_client_info(snd_seq_t *s,int id,snd_seq_client_info_t *c) {
    int st = state();
    if ((st=='2' && id==42) || (id==55 && (st=='1'||st=='2'||st=='R'))) {
        snd_seq_client_info_set_client(c,id);
    snd_seq_client_info_set_name(c,id==42?"Pads":st=='R'?"Changed":"Fennel");
        return 0;
    }
    return -ENOENT;
}
int snd_seq_query_next_client(snd_seq_t *s,snd_seq_client_info_t *c) {
    int prev = snd_seq_client_info_get_client(c);
    if (prev<42 && snd_seq_get_any_client_info(s,42,c)==0) return 0;
    if (prev<55) return snd_seq_get_any_client_info(s,55,c);
    return -ENOENT;
}
int snd_seq_get_any_port_info(snd_seq_t *s,int id,int port,snd_seq_port_info_t *p) {
    int st = state();
    if (port!=0 || st=='0' || st=='X' || (id==42 && st!='2')) return -ENOENT;
    snd_seq_port_info_set_client(p,id);
    snd_seq_port_info_set_port(p,0);
    snd_seq_port_info_set_name(p,"USB MIDI");
    snd_seq_port_info_set_capability(p, SND_SEQ_PORT_CAP_READ|SND_SEQ_PORT_CAP_SUBS_READ|SND_SEQ_PORT_CAP_WRITE|SND_SEQ_PORT_CAP_SUBS_WRITE);
    snd_seq_port_info_set_type(p, SND_SEQ_PORT_TYPE_MIDI_GENERIC);
    return 0;
}
int snd_seq_query_next_port(snd_seq_t *s,snd_seq_port_info_t *p) {
    if (snd_seq_port_info_get_port(p)==0) return -ENOENT;
    return snd_seq_get_any_port_info(s,snd_seq_port_info_get_client(p),0,p);
}
int snd_seq_create_port(snd_seq_t *s,snd_seq_port_info_t *p) {
    snd_seq_port_info_set_port(p,1);return 0;
}
int snd_seq_delete_port(snd_seq_t *s,int p) {return 0;}
int snd_seq_create_simple_port(snd_seq_t *s,const char *name, unsigned int caps, unsigned int type) {return 1;}
int snd_seq_event_output_direct(snd_seq_t *s, snd_seq_event_t *ev) {
    FILE *f = fopen(getenv("FIXTURE_OUT"), "a");
    if (!f) abort();
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    fprintf(f, "%ld.%06ld ",now.tv_sec,now.tv_nsec/1000);
    switch (ev->type) {
      case SND_SEQ_EVENT_NOTEON:
      case SND_SEQ_EVENT_NOTEOFF:
        fprintf(f,"%s %d %d %d\n",ev->type==SND_SEQ_EVENT_NOTEON?"on":"off",ev->data.note.channel+1,ev->data.note.note,ev->data.note.velocity);
        break;
      case SND_SEQ_EVENT_CONTROLLER:
        fprintf(f,"cc %d %d %d\n",ev->data.control.channel+1,ev->data.control.param,ev->data.control.value); break;
      case SND_SEQ_EVENT_PITCHBEND:
        fprintf(f,"bend %d %d\n",ev->data.control.channel+1,ev->data.control.value); break;
      case SND_SEQ_EVENT_CHANPRESS:
        fprintf(f,"pressure %d %d\n",ev->data.control.channel+1,ev->data.control.value); break;
      default: abort();
    }
    fclose(f);
    return state()=='0'?-EIO:0;
}
int snd_seq_subscribe_port(snd_seq_t *s,snd_seq_port_subscribe_t *sub) {
    int id = snd_seq_port_subscribe_get_sender(sub)->client;
    if (id==88) {
        int dest=snd_seq_port_subscribe_get_dest(sub)->client;
        trace("output",dest);
        return dest==55?0:-EPERM;
    }
    trace("subscribe",id);
    if(id!=55) return -EPERM;
    struct stat st;
    if (stat(getenv("FIXTURE_MIDI"),&st)!=0 || !S_ISFIFO(st.st_mode)) return -EINVAL;
    s->fd = open(getenv("FIXTURE_MIDI"), O_RDWR|O_NONBLOCK|O_CLOEXEC);
    return s->fd<0 ? -EIO:0;
}
int snd_seq_unsubscribe_port(snd_seq_t *s,snd_seq_port_subscribe_t *sub) {
    trace("unsubscribe",snd_seq_port_subscribe_get_sender(sub)->client);
    return 0;
}
int snd_seq_poll_descriptors_count(snd_seq_t *s,short events){return 1;}
int snd_seq_poll_descriptors(snd_seq_t *s,struct pollfd *p,unsigned space,short events){
    if(space==0)return -ENOSPC;
    p[0]=(struct pollfd){.fd=s->fd,.events=POLLIN};
    return 1;
}
int snd_seq_event_input_pending(snd_seq_t *s,int fetch){
    struct pollfd f={.fd=s->fd,.events=POLLIN};
    return poll(&f,1,0)>0 && (f.revents&POLLIN);
}
int snd_seq_event_input(snd_seq_t *s,snd_seq_event_t **out) {
    unsigned char msg[3];
    if (read(s->fd,msg,3)!=3) return -EAGAIN;
    snd_seq_event_t *ev=&s->event;
    snd_seq_ev_clear(ev);
    ev->source.client=55;
    switch (msg[0]>>4) {
      case 8: snd_seq_ev_set_noteoff(ev,msg[0]&15,msg[1],msg[2]); break;
      case 9: snd_seq_ev_set_noteon(ev,msg[0]&15,msg[1],msg[2]); break;
      case 11: snd_seq_ev_set_controller(ev,msg[0]&15,msg[1],msg[2]); break;
      case 13: snd_seq_ev_set_chanpress(ev,msg[0]&15,msg[1]); break;
      case 14: snd_seq_ev_set_pitchbend(ev,msg[0]&15,(msg[1]|(msg[2]<<7))-8192); break;
      default: abort();
    }
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC,&now);
    ev->flags |= SND_SEQ_TIME_STAMP_REAL;
    ev->time.time.tv_sec=now.tv_sec;
    ev->time.time.tv_nsec=now.tv_nsec;
    *out=ev;
    return 0;
}
